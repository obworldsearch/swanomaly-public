//! A node behind a short cache, so that a slow node does not make every page wait.
//!
//! The reads the website shows on every visit (the table registry, the network summary, the supply and the AI score) change at
//! most once per block, yet each of them takes the node's lock. When the node is busy they queue behind block validation and
//! share handling, and a page then waits tens of seconds. This wrapper keeps the last good answer of each read: it is served
//! as long as it is younger than [`FRESH`], refreshed with a bounded wait ([`PATIENCE`]) after that, and served stale (never
//! older than what the node last said) when the node does not answer in time. Account reads, broadcasts and block proofs are
//! never cached.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{AccountView, AiView, NodeApi, NodeNetwork, SupplyView, TableView};

/// How long an answer is served without asking the node again.
pub const FRESH: Duration = Duration::from_secs(15);
/// The longest a refresh waits for the node.
pub const PATIENCE: Duration = Duration::from_secs(4);

/// The last good answer of one read and when it was obtained.
struct Slot<T>(Mutex<Option<(Instant, T)>>);

impl<T: Clone> Slot<T> {
    fn new() -> Slot<T> {
        Slot(Mutex::new(None))
    }

    fn get(&self) -> Option<(Instant, T)> {
        self.0.lock().ok().and_then(|g| g.clone())
    }

    fn put(&self, value: &T) {
        if let Ok(mut g) = self.0.lock() {
            *g = Some((Instant::now(), value.clone()));
        }
    }

    /// The cached value when it is younger than `fresh`; otherwise `fetch` within `patience`; otherwise the stale value, else the error.
    async fn read<F>(&self, fresh: Duration, patience: Duration, fetch: F) -> Result<T, String>
    where
        F: std::future::Future<Output = Result<T, String>>,
    {
        let cached = self.get();
        if let Some((at, value)) = &cached
            && at.elapsed() < fresh
        {
            return Ok(value.clone());
        }
        let fetched = match tokio::time::timeout(patience, fetch).await {
            Ok(r) => r,
            Err(_) => Err("the node did not answer in time".to_string()),
        };
        match (fetched, cached) {
            (Ok(value), _) => {
                self.put(&value);
                Ok(value)
            }
            (Err(_), Some((_, stale))) => Ok(stale),
            (Err(e), None) => Err(e),
        }
    }
}

/// A node whose slow-changing reads are cached.
pub struct CachedNode {
    inner: Arc<dyn NodeApi>,
    fresh: Duration,
    patience: Duration,
    tables: Slot<Vec<TableView>>,
    network: Slot<NodeNetwork>,
    supply: Slot<SupplyView>,
    models: Slot<AiView>,
}

impl CachedNode {
    /// Wraps `inner`.
    #[must_use]
    pub fn new(inner: Arc<dyn NodeApi>) -> CachedNode {
        CachedNode::with_timing(inner, FRESH, PATIENCE)
    }

    /// Wraps `inner` with other durations (tests).
    #[must_use]
    pub fn with_timing(inner: Arc<dyn NodeApi>, fresh: Duration, patience: Duration) -> CachedNode {
        CachedNode {
            inner,
            fresh,
            patience,
            tables: Slot::new(),
            network: Slot::new(),
            supply: Slot::new(),
            models: Slot::new(),
        }
    }
}

#[tonic::async_trait]
impl NodeApi for CachedNode {
    async fn account(&self, address: &str) -> Result<AccountView, String> {
        self.inner.account(address).await
    }

    async fn send(&self, raw: Vec<u8>) -> Result<String, String> {
        self.inner.send(raw).await
    }

    async fn tables(&self) -> Result<Vec<TableView>, String> {
        self.tables.read(self.fresh, self.patience, self.inner.tables()).await
    }

    async fn sponsorships(&self) -> Result<Vec<crate::SponsorshipView>, String> {
        self.inner.sponsorships().await
    }

    async fn network(&self) -> Result<NodeNetwork, String> {
        self.network.read(self.fresh, self.patience, self.inner.network()).await
    }

    async fn supply(&self) -> Result<SupplyView, String> {
        self.supply.read(self.fresh, self.patience, self.inner.supply()).await
    }

    async fn models(&self) -> Result<AiView, String> {
        self.models.read(self.fresh, self.patience, self.inner.models()).await
    }

    // Without this line the trait's default answers for the node, and `/v1/ai/{table_id}/weights` is an error for every model.
    async fn model_weights(&self, table_id: u32, height: Option<u64>) -> Result<Option<crate::AiWeightsView>, String> {
        self.inner.model_weights(table_id, height).await
    }

    async fn raw_block(&self, height: u64) -> Result<Vec<u8>, String> {
        self.inner.raw_block(height).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A node that answers `tables` after `delay`, and counts the calls.
    struct Slow {
        delay: Duration,
        calls: AtomicU32,
        fail: bool,
    }

    #[tonic::async_trait]
    impl NodeApi for Slow {
        async fn account(&self, _: &str) -> Result<AccountView, String> {
            Err("unused".into())
        }
        async fn send(&self, _: Vec<u8>) -> Result<String, String> {
            Err("unused".into())
        }
        async fn tables(&self) -> Result<Vec<TableView>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            if self.fail { Err("node error".into()) } else { Ok(Vec::new()) }
        }
        /// "This table has no model": an answer, which the trait's default (an error) is not.
        async fn model_weights(&self, _: u32, _: Option<u64>) -> Result<Option<crate::AiWeightsView>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }
    }

    /// The deployed API reads through this wrapper: every read the node answers must reach the node, never the trait's default.
    #[tokio::test]
    async fn model_weights_are_asked_of_the_node() {
        let slow = Arc::new(Slow { delay: Duration::from_millis(1), calls: AtomicU32::new(0), fail: false });
        let node = CachedNode::new(slow.clone());
        assert!(node.model_weights(1003, None).await.unwrap().is_none());
        assert_eq!(slow.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_fresh_answer_is_served_without_asking_the_node_again() {
        let slow = Arc::new(Slow { delay: Duration::from_millis(1), calls: AtomicU32::new(0), fail: false });
        let node = CachedNode::with_timing(slow.clone(), Duration::from_millis(150), Duration::from_secs(5));
        node.tables().await.unwrap();
        node.tables().await.unwrap();
        assert_eq!(slow.calls.load(Ordering::SeqCst), 1);
        tokio::time::sleep(Duration::from_millis(200)).await;
        node.tables().await.unwrap();
        assert_eq!(slow.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_node_that_does_not_answer_in_time_gets_the_stale_answer() {
        let quick = Slow { delay: Duration::from_millis(1), calls: AtomicU32::new(0), fail: false };
        let stuck = Slow { delay: Duration::from_secs(30), calls: AtomicU32::new(0), fail: false };
        let (fresh, patience) = (Duration::from_millis(50), Duration::from_millis(100));
        // Fill the cache from a quick node, let it go stale, then ask a node that does not answer within the patience.
        let slot: Slot<Vec<TableView>> = Slot::new();
        assert_eq!(slot.read(fresh, patience, quick.tables()).await.unwrap(), Vec::<TableView>::new());
        tokio::time::sleep(Duration::from_millis(80)).await;
        let started = Instant::now();
        assert_eq!(slot.read(fresh, patience, stuck.tables()).await.unwrap(), Vec::<TableView>::new());
        assert!(started.elapsed() < Duration::from_secs(5), "waited for the stuck node");
    }

    #[tokio::test]
    async fn without_any_earlier_answer_the_error_comes_back() {
        let failing = Arc::new(Slow { delay: Duration::from_millis(1), calls: AtomicU32::new(0), fail: true });
        let node = CachedNode::new(failing);
        assert!(node.tables().await.is_err());
    }
}
