//! Block proofs already built, by block hash (ADR 0106 §4), so that visitors verifying the same
//! blocks cost the node one read each, and a budget of node reads for the proofs, so that no number
//! of visitors can use up the node's limit, which the whole API shares.
//!
//! A proof is stored under the hash computed from the block it was built from, so an entry never
//! goes stale: after a reorganisation another hash is asked for. Only the public
//! [`ProofView`] is kept, never the block.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use swanomaly_rpc::server::RateLimiter;

use crate::proof::ProofView;

/// Proofs kept at most, in bytes of their text fields and a fixed share per entry. The least
/// recently used go first. An engineering size, not a protocol figure.
pub const CACHE_BYTES: usize = 64 << 20;

/// The node reads the proofs may use: at once, then per second. Half of the node's own limit for
/// one client (200 at once, then 50 per second, `swanomaly-rpc`), which leaves the other half to
/// the other pages, and to an indexer on the same host.
pub const NODE_READS_BURST: u32 = 100;
/// Sustained node reads per second for the proofs.
pub const NODE_READS_PER_SECOND: u32 = 25;

/// Reads of one hash wait for one another on one of these locks.
const STRIPES: usize = 64;

/// What an entry costs beyond its text fields.
const ENTRY_BYTES: usize = 512;

/// Why there is no proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheError {
    /// The budget of node reads is spent: try again shortly.
    Busy,
    /// The read or the decoding failed (its message).
    Failed(String),
}

#[derive(Default)]
struct Entries {
    by_hash: HashMap<String, (Arc<ProofView>, usize, u64)>,
    by_use: BTreeMap<u64, String>,
    bytes: usize,
    clock: u64,
}

/// The cache and the budget of node reads.
pub struct ProofCache {
    capacity: usize,
    entries: Mutex<Entries>,
    reading: Vec<tokio::sync::Mutex<()>>,
    reads: RateLimiter,
}

/// A poisoned lock only means a panic elsewhere: the entries stay whole proofs.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn size(p: &ProofView) -> usize {
    ENTRY_BYTES + p.header.len() + p.share_leaves.iter().map(|l| l.len() + size_of::<String>()).sum::<usize>()
}

impl Default for ProofCache {
    fn default() -> Self {
        ProofCache::new(CACHE_BYTES, NODE_READS_BURST, NODE_READS_PER_SECOND)
    }
}

impl ProofCache {
    /// A cache of at most `capacity` bytes whose misses spend a budget of node reads.
    #[must_use]
    pub fn new(capacity: usize, burst: u32, per_second: u32) -> ProofCache {
        ProofCache {
            capacity,
            entries: Mutex::new(Entries::default()),
            reading: (0..STRIPES).map(|_| tokio::sync::Mutex::new(())).collect(),
            reads: RateLimiter::new(burst, per_second),
        }
    }

    /// The proof of the block `hash`, if it is kept.
    pub fn get(&self, hash: &str) -> Option<Arc<ProofView>> {
        let mut guard = lock(&self.entries);
        let e = &mut *guard;
        let (view, _, used) = e.by_hash.get_mut(hash)?;
        e.clock += 1;
        e.by_use.remove(used);
        *used = e.clock;
        e.by_use.insert(e.clock, hash.to_string());
        Some(Arc::clone(view))
    }

    fn insert(&self, view: &Arc<ProofView>) {
        let bytes = size(view);
        let mut guard = lock(&self.entries);
        let e = &mut *guard;
        if bytes > self.capacity || e.by_hash.contains_key(&view.hash) {
            return;
        }
        while e.bytes + bytes > self.capacity {
            let Some((_, oldest)) = e.by_use.pop_first() else { break };
            if let Some((_, freed, _)) = e.by_hash.remove(&oldest) {
                e.bytes -= freed;
            }
        }
        e.clock += 1;
        e.bytes += bytes;
        e.by_use.insert(e.clock, view.hash.clone());
        e.by_hash.insert(view.hash.clone(), (Arc::clone(view), bytes, e.clock));
    }

    /// The proof of the block `hash`: kept, or built by `read`, which costs one node read of the
    /// budget. Concurrent requests for the same hash wait for one read instead of each making
    /// theirs. A failure is not kept. `read` may find another block than `hash` (a
    /// reorganisation under way): its proof is returned, and kept under its own hash.
    pub async fn get_or_read<F>(&self, hash: &str, read: impl FnOnce() -> F) -> Result<Arc<ProofView>, CacheError>
    where
        F: Future<Output = Result<ProofView, String>>,
    {
        if let Some(view) = self.get(hash) {
            return Ok(view);
        }
        let stripe = hash.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(usize::from(b))) % STRIPES;
        let _turn = match self.reading.get(stripe) {
            Some(m) => Some(m.lock().await),
            None => None,
        };
        // Whoever held the lock may have read this very block.
        if let Some(view) = self.get(hash) {
            return Ok(view);
        }
        if !self.reads.allow(IpAddr::V4(Ipv4Addr::UNSPECIFIED), Instant::now()) {
            return Err(CacheError::Busy);
        }
        let view = Arc::new(read().await.map_err(CacheError::Failed)?);
        self.insert(&view);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::proof::BreakdownView;

    fn view(hash: &str) -> ProofView {
        ProofView {
            height: 1,
            chain_id: 3,
            hash: hash.to_string(),
            header: "ab".repeat(100),
            share_leaves: Vec::new(),
            trace_digest: None,
            nonce: None,
            rewards: BreakdownView {
                subsidy: 0,
                fees: 0,
                winner: 0,
                round_pool: 0,
                founder_operations: 0,
                founder_vesting: 0,
                fee_burn: 0,
            },
        }
    }

    async fn ask(cache: &ProofCache, reads: &AtomicU32, hash: &str) -> Result<Arc<ProofView>, CacheError> {
        cache
            .get_or_read(hash, || async {
                reads.fetch_add(1, Ordering::SeqCst);
                // Long enough for every other visitor to arrive meanwhile.
                tokio::time::sleep(Duration::from_millis(5)).await;
                Ok(view(hash))
            })
            .await
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn many_visitors_verifying_the_same_blocks_cost_one_read_per_block() {
        let cache = Arc::new(ProofCache::new(CACHE_BYTES, NODE_READS_BURST, NODE_READS_PER_SECOND));
        let reads = Arc::new(AtomicU32::new(0));
        let visitors: Vec<_> = (0..20)
            .map(|_| {
                let (cache, reads) = (Arc::clone(&cache), Arc::clone(&reads));
                tokio::spawn(async move {
                    for block in 0..40 {
                        let hash = format!("{block:064x}");
                        assert_eq!(ask(&cache, &reads, &hash).await.unwrap().hash, hash);
                    }
                })
            })
            .collect();
        for v in visitors {
            v.await.unwrap();
        }
        assert_eq!(reads.load(Ordering::SeqCst), 40);
    }

    #[tokio::test]
    async fn the_budget_bounds_the_reads_of_new_blocks_and_kept_blocks_cost_none() {
        let cache = ProofCache::new(CACHE_BYTES, 3, 1);
        let reads = AtomicU32::new(0);
        for hash in ["a", "b", "c"] {
            ask(&cache, &reads, hash).await.unwrap();
        }
        assert_eq!(ask(&cache, &reads, "d").await, Err(CacheError::Busy));
        for _ in 0..50 {
            ask(&cache, &reads, "a").await.unwrap();
        }
        assert_eq!(reads.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn failures_are_not_kept_and_another_block_is_kept_under_its_own_hash() {
        let cache = ProofCache::default();
        let failed = cache.get_or_read("a", || async { Err("rate limited".to_string()) }).await;
        assert_eq!(failed, Err(CacheError::Failed("rate limited".into())));
        assert_eq!(cache.get("a"), None);
        // The node answers with the block that replaced "a" at that height.
        let got = cache.get_or_read("a", || async { Ok(view("b")) }).await.unwrap();
        assert_eq!(got.hash, "b");
        assert_eq!((cache.get("a"), cache.get("b").map(|v| v.hash.clone())), (None, Some("b".into())));
    }

    #[tokio::test]
    async fn the_least_recently_used_proofs_leave_a_full_cache() {
        let one = size(&view("a"));
        let cache = ProofCache::new(2 * one, 100, 1);
        let reads = AtomicU32::new(0);
        ask(&cache, &reads, "a").await.unwrap();
        ask(&cache, &reads, "b").await.unwrap();
        cache.get("a").unwrap();
        ask(&cache, &reads, "c").await.unwrap();
        assert!(cache.get("a").is_some() && cache.get("c").is_some());
        assert_eq!(cache.get("b"), None);
        // A proof larger than the whole cache is served and not kept.
        let small = ProofCache::new(one - 1, 100, 1);
        assert_eq!(ask(&small, &reads, "a").await.unwrap().hash, "a");
        assert_eq!(small.get("a"), None);
    }
}
