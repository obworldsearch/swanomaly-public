//! The running node: chain, mempool, JSON-RPC, P2P sync and gossip, and the devnet producer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use borsh::BorshDeserialize;
use rand::SeedableRng;
use rand::rngs::StdRng;
use ruint::aliases::U256;
use tokio::sync::{broadcast, mpsc};

use swanomaly_mempool::{Mempool, MempoolConfig, StoreView};
use swanomaly_p2p::{
    Command, Event, Keypair, Multiaddr, P2pConfig, SYNC_MAX_BLOCKS, SYNC_MAX_BYTES, SYNC_MAX_HEADERS, SyncRequest,
    SyncResponse,
};
use swanomaly_primitives::block::{Block, BlockHeader, ShareLeaf};
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::params::{MAX_BLOCK_SIZE, PRUNED_BODIES, SNAPSHOT_INTERVAL};
use swanomaly_primitives::state::TableState;
use swanomaly_primitives::transaction::SignedTransaction;
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::{
    AccountInfo, Backend, BlockId, DifficultyInfo, DrawInfo, NetworkInfo, RpcConfig, RpcError, TemplateInfo, TipEvent,
};
use swanomaly_state::genesis::Genesis;
use swanomaly_state::transition::{RoundParams, TemplateRequest, check_share};
use swanomaly_state::{BlockError, Overlay};

use crate::chain::{Accepted, Chain, ChainError};
use crate::db::ChainDb;
use crate::devnet::DevnetKeys;

/// Node clock in Unix seconds. Used only by the future-time rule and for templates.
#[must_use]
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Most shares kept per round: well above the 128 that are paid, so a flood cannot grow the pool without bound.
const SHARE_POOL_ROUND_CAP: usize = 1_024;

/// What the node did with a share handed to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareStatus {
    /// Replayed, new, and kept for the round it belongs to.
    Kept {
        /// The round is the one the tip closed, so the next block pays it and the templates change.
        closed_round: bool,
    },
    /// Already known.
    Duplicate,
    /// The round it belongs to is no longer (or not yet) near the tip.
    Stale,
    /// The round is the right one but its pool already holds [`SHARE_POOL_ROUND_CAP`] shares: this one is not kept (W7). Not an
    /// error of the miner: the pool simply cannot hold more for this round.
    RoundFull,
}

/// Shares of the round the tip closed and of the round being mined on top of it, each replayed by this node before it was kept
/// (ADR 0139). They are paid in the next block, at most 128 of them.
/// How long a template built for a miner is handed out again while the tip and the paid shares are the same. A template costs the
/// node lock for the whole replay of the shares it pays; without this, every miner stream asks for a new one on each event and
/// the node spends all its time on them.
const TEMPLATE_REUSE: Duration = Duration::from_secs(5);
/// A duration in whole milliseconds for the log, saturating.
pub(crate) fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// An operation on the node lock slower than this is written to the log, so that a slow node can be traced to what holds the lock.
const SLOW_OP: Duration = Duration::from_millis(300);
/// Most miner addresses kept in the template cache.
const TEMPLATE_CACHE_CAP: usize = 1024;

/// Templates the node builds (a template served from the cache costs nothing): a burst, then one more every `TEMPLATE_BUILD_EVERY`. A build holds
/// the node lock for 0.5 to 1.4 s on a busy chain and the miner address is free to choose, so without a bound one client holds the lock with a
/// new address per call (review 2026-12-19, H4). One build every 3 s keeps the lock under a third of the time; an honest address costs one
/// build per tip (every 120 s), so a node serves about 36 miner addresses.
const TEMPLATE_BUILD_BURST: u64 = 20;
const TEMPLATE_BUILD_EVERY: Duration = Duration::from_secs(3);

/// The budget of template builds, in thousandths of a build.
#[derive(Debug)]
struct TemplateBudget {
    milli: u64,
    at: Instant,
    burst: u64,
    every_ms: u64,
}

/// What one peer may ask of this node: a burst of `PEER_BURST` units, then `PEER_REFILL` per second. A request costs what it makes the node read
/// (a status 1, a header batch 5, blocks 4 plus the count, a snapshot piece 8), so an honest sync (a few batches in flight) never meets it and a
/// peer that asks for ever more is answered with nothing and, if it goes on, banned (review 2026-12-19, M4: there was no budget per peer).
const PEER_BURST: u64 = 200;
const PEER_REFILL: u64 = 40;
/// Refusals in a row after which the peer is banned.
const PEER_REFUSALS_BAN: u32 = 200;
/// Most peers whose budget is kept.
const PEER_BUDGETS_CAP: usize = 2048;

/// The cost of a request, in units of the peer's budget.
fn request_cost(request: &SyncRequest) -> u64 {
    match request {
        SyncRequest::Status => 1,
        SyncRequest::Headers { .. } => 5,
        SyncRequest::Blocks { count, .. } => 4 + u64::from((*count).min(SYNC_MAX_BLOCKS)),
        SyncRequest::BlocksByHash { hashes } => 4 + hashes.len().min(SYNC_MAX_BLOCKS as usize) as u64,
        SyncRequest::SnapshotList | SyncRequest::SnapshotChunk { .. } => 8,
    }
}

/// How a peer's request is answered.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    /// Serve it.
    Serve,
    /// Answer with an empty reply: the peer is above its budget.
    Refuse,
    /// Refused so many times in a row that the peer is banned.
    Ban,
}

/// The budgets of the peers that ask this node for data.
#[derive(Debug, Default)]
pub(crate) struct PeerBudgets {
    peers: BTreeMap<swanomaly_p2p::PeerId, PeerBudget>,
}

#[derive(Debug)]
struct PeerBudget {
    milli: u64,
    at: Instant,
    refused: u32,
}

impl PeerBudgets {
    /// Charges `cost` to `peer` at `now`. The status request is always served (it costs next to nothing and a peer needs it to know us); a
    /// request above the budget is refused, and a peer refused `PEER_REFUSALS_BAN` times with no request served in between is banned.
    pub(crate) fn admit(&mut self, peer: swanomaly_p2p::PeerId, cost: u64, now: Instant) -> Admission {
        if self.peers.len() >= PEER_BUDGETS_CAP && !self.peers.contains_key(&peer) {
            // Forget the peers that are back to a full budget: they cost nothing to meet again.
            self.peers.retain(|_, b| b.milli < PEER_BURST * 1000);
        }
        let b = self.peers.entry(peer).or_insert(PeerBudget { milli: PEER_BURST * 1000, at: now, refused: 0 });
        let elapsed_ms = millis(now.saturating_duration_since(b.at));
        b.milli = b.milli.saturating_add(elapsed_ms.saturating_mul(PEER_REFILL)).min(PEER_BURST * 1000);
        b.at = now;
        if cost <= 1 {
            return Admission::Serve;
        }
        if b.milli >= cost * 1000 {
            b.milli -= cost * 1000;
            b.refused = 0;
            Admission::Serve
        } else {
            b.refused += 1;
            if b.refused >= PEER_REFUSALS_BAN { Admission::Ban } else { Admission::Refuse }
        }
    }
}

/// The empty answer to a request that is refused.
fn empty_answer(request: &SyncRequest) -> Option<SyncResponse> {
    Some(match request {
        SyncRequest::Status => return None,
        SyncRequest::Headers { .. } => SyncResponse::Headers(Vec::new()),
        SyncRequest::Blocks { .. } | SyncRequest::BlocksByHash { .. } => SyncResponse::Blocks(Vec::new()),
        SyncRequest::SnapshotList => SyncResponse::Snapshots(Vec::new()),
        SyncRequest::SnapshotChunk { height, index } => SyncResponse::Chunk { height: *height, index: *index, data: Vec::new() },
    })
}

/// A template handed to a miner, with what it was built on.
struct CachedTemplate {
    at: Instant,
    tip: Hash,
    paid_pool: usize,
    info: TemplateInfo,
}

#[derive(Default)]
struct SharePool {
    rounds: BTreeMap<(u64, Hash), Vec<ShareLeaf>>,
    seen: BTreeSet<Hash>,
}

impl SharePool {
    /// Keeps the rounds at `tip_height` (closed) and above (open); forgets older ones.
    fn prune(&mut self, tip_height: u64) {
        self.rounds.retain(|(height, _), _| *height >= tip_height);
        self.seen = self.rounds.values().flatten().filter_map(|l| l.commitment().ok()).collect();
    }
}

/// Chain and mempool behind one lock.
pub struct Node {
    /// Chain.
    pub chain: Chain,
    /// Transaction pool.
    pub mempool: Mempool,
    /// Replayed shares of the rounds near the tip.
    shares: SharePool,
    /// When the tip last changed.
    tip_changed_at: std::time::Instant,
    /// Devnet only: templates (the producer's and the real miners') take the timestamp `parent + TARGET_BLOCK_TIME` instead of the
    /// wall clock, so a devnet that mines far faster than 120 s a block does not see its difficulty climb (ASERT).
    pub schedule_time: bool,
    /// ADR 0167: check the registry against this build (set by `run` on the testnet and the mainnet; off in the devnet and in tests).
    guard_tables: bool,
    /// Set when the registry no longer matches this build: no block is connected after that.
    table_halt: Option<String>,
}

impl Node {
    /// Opens the node's database.
    pub fn open(data_dir: &std::path::Path, genesis: Option<&Genesis>) -> Result<Node, ChainError> {
        let db = ChainDb::open(&data_dir.join("chain"))?;
        let chain = Chain::open(db, genesis)?;
        let mempool = Mempool::new(MempoolConfig::new(chain.chain_id()));
        Ok(Node {
            chain,
            mempool,
            shares: SharePool::default(),
            tip_changed_at: std::time::Instant::now(),
            schedule_time: false,
            guard_tables: false,
            table_halt: None,
        })
    }

    /// ADR 0167: turns the check of the registry against this build on, and runs it now.
    ///
    /// # Errors
    /// The problems, when an Active table of the registry does not match this build.
    pub fn guard_tables(&mut self) -> Result<(), ChainError> {
        self.guard_tables = true;
        self.check_tables();
        self.table_halt.clone().map_or(Ok(()), |m| Err(ChainError::BuildMismatch(m)))
    }

    /// Whether the node stopped because this build does not match the registry.
    #[must_use]
    pub fn table_halt(&self) -> Option<&str> {
        self.table_halt.as_deref()
    }

    fn check_tables(&mut self) {
        if !self.guard_tables || self.table_halt.is_some() {
            return;
        }
        let Ok(tables) = Overlay::new(self.chain.store()).tables() else { return };
        let problems = crate::calibration::registry_problems(&tables);
        if !problems.is_empty() {
            let message = problems.join("; ");
            tracing::error!(%message, "TABLE BUILD MISMATCH: this build does not match the table registry; no block is connected until the node runs the right build (ADR 0167)");
            self.table_halt = Some(message);
        }
    }

    /// The shares the next block pays: those of the round the tip closed, sorted and capped (§6.12).
    fn current_shares(&self) -> Vec<ShareLeaf> {
        let tip = self.chain.tip();
        if tip.height == 0 {
            return Vec::new();
        }
        let mut pooled = self.shares.rounds.get(&(tip.height, tip.prev_hash)).cloned().unwrap_or_default();
        // After a stall the shares of one round can carry different difficulties (ADR 0151); only those of the round the tip
        // closed are paid, so the block carries a list every node accepts.
        pooled
            .retain(|s| s.template.difficulty_bits == tip.difficulty_bits && s.template.rarity_bits == tip.rarity_bits);
        swanomaly_consensus::rules::select_paid_shares(pooled)
    }

    /// Shares pooled for the round the tip closed (what the next template pays, before the selection).
    fn closed_round_pool(&self) -> usize {
        let tip = self.chain.tip();
        self.shares.rounds.get(&(tip.height, tip.prev_hash)).map_or(0, Vec::len)
    }

    /// Time since the tip changed.
    #[must_use]
    pub fn tip_age(&self) -> Duration {
        self.tip_changed_at.elapsed()
    }

    /// The round a share belongs to and what it must carry, or an error when it is not near the tip.
    fn round_of_share(&self, leaf: &ShareLeaf) -> Result<RoundParams, BlockError> {
        let tip = self.chain.tip();
        let key = (leaf.template.height, leaf.template.prev_hash);
        if tip.height > 0 && key == (tip.height, tip.prev_hash) {
            Ok(RoundParams::of_block(tip))
        } else if key == (tip.height + 1, self.chain.tip_hash()) {
            let expected = self.chain.expected_next_at(leaf.template.timestamp)?;
            Ok(RoundParams::open(tip.height + 1, self.chain.tip_hash(), &expected))
        } else {
            Err(BlockError::Shares("not a round near the tip"))
        }
    }

    /// Keeps a share that was replayed against `round`, unless the tip moved on meanwhile.
    pub(crate) fn keep_share(&mut self, round: &RoundParams, leaf: ShareLeaf) -> ShareStatus {
        let tip = self.chain.tip();
        let closed = tip.height > 0 && (round.height, round.prev_hash) == (tip.height, tip.prev_hash);
        let open = (round.height, round.prev_hash) == (tip.height + 1, self.chain.tip_hash());
        let Ok(commitment) = leaf.commitment() else { return ShareStatus::Stale };
        if !(closed || open) {
            return ShareStatus::Stale;
        }
        if !self.shares.seen.insert(commitment) {
            return ShareStatus::Duplicate;
        }
        let pool = self.shares.rounds.entry((round.height, round.prev_hash)).or_default();
        if pool.len() >= SHARE_POOL_ROUND_CAP {
            self.shares.seen.remove(&commitment);
            return ShareStatus::RoundFull;
        }
        pool.push(leaf);
        ShareStatus::Kept { closed_round: closed }
    }

    fn view(&self) -> StoreView<'_> {
        StoreView { store: self.chain.store(), next_height: self.chain.height() + 1 }
    }

    /// Submits a block and keeps the pool in step with the new tip.
    pub fn accept_block(&mut self, block: Block, clock: u64) -> Result<Accepted, ChainError> {
        if let Some(m) = &self.table_halt {
            return Err(ChainError::BuildMismatch(m.clone()));
        }
        let outcome = self.chain.submit(block, clock)?;
        if let Accepted::Extended { .. } | Accepted::Reorganised { .. } = &outcome {
            self.check_tables();
        }
        if let Accepted::Extended { .. } | Accepted::Reorganised { .. } = &outcome {
            let disconnected: Vec<SignedTransaction> = match &outcome {
                Accepted::Reorganised { disconnected, .. } => {
                    disconnected.iter().flat_map(|b| b.body.transactions.iter().cloned()).collect()
                }
                _ => Vec::new(),
            };
            self.tip_changed_at = std::time::Instant::now();
            self.shares.prune(self.chain.height());
            let Node { chain, mempool, .. } = self;
            let view = StoreView { store: chain.store(), next_height: chain.height() + 1 };
            mempool.on_block(&[], &view);
            mempool.readd(disconnected, &view);
        }
        Ok(outcome)
    }

    /// A template on the tip with the best pooled transactions.
    pub fn template(&self, miner: Address, clock: u64) -> Result<swanomaly_state::transition::Assembled, BlockError> {
        self.template_and_shares(miner, clock).map(|(a, _)| a)
    }

    /// Drops from the pool the transactions that a consensus rule refused while `assembled` was built from the current pool (for example a
    /// sponsorship over a cap), with the same sender's later nonces. Left in, they keep their nonce, and a sender who sends the same nonce
    /// again is answered "replacement fee too low" until the fee is raised by 10 %. A transaction refused for another reason (balance,
    /// ordering) stays: that can change with the next block. Call it with the lock that built the template still held. Returns how many were dropped.
    pub fn drop_refused(&mut self, assembled: &swanomaly_state::transition::Assembled) -> usize {
        if assembled.executed.rejected.is_empty() {
            return 0;
        }
        let candidates = self.mempool.select(&self.view(), MAX_BLOCK_SIZE);
        let ids: Vec<Hash> = assembled
            .executed
            .rejected
            .iter()
            .filter(|(_, e)| matches!(e, swanomaly_state::TxError::Consensus(_)))
            .filter_map(|(i, _)| candidates.get(*i).and_then(|t| t.tx.id().ok()))
            .collect();
        let mut dropped = 0;
        for id in ids {
            dropped += self.mempool.drop_with_descendants(&id).len();
        }
        if dropped > 0 {
            tracing::info!(dropped, "transactions refused by a consensus rule were dropped from the pool");
        }
        dropped
    }

    /// A template on the tip, paying the shares of the round the tip closed; the block must carry the same list.
    pub fn template_and_shares(
        &self,
        miner: Address,
        clock: u64,
    ) -> Result<(swanomaly_state::transition::Assembled, Vec<ShareLeaf>), BlockError> {
        let shares = self.current_shares();
        let clock = if self.schedule_time {
            let tip = self.chain.tip_hash();
            self.chain.header(&tip).map_or(clock, |h| h.timestamp + swanomaly_primitives::params::TARGET_BLOCK_TIME)
        } else {
            clock
        };
        let req = TemplateRequest {
            miner,
            timestamp: clock.max(self.chain.next_min_timestamp()),
            candidates: self.mempool.select(&self.view(), MAX_BLOCK_SIZE),
            share_payouts: shares.clone(),
        };
        Ok((self.chain.template(&req)?, shares))
    }
}

/// Shared handles of a running node.
#[derive(Clone)]
pub struct Shared {
    node: Arc<Mutex<Node>>,
    tips: broadcast::Sender<TipEvent>,
    p2p: Option<mpsc::Sender<Command>>,
    peers: Arc<AtomicUsize>,
    chain_id: u32,
    snapshots: Option<PathBuf>,
    snapshot_interval: u64,
    snapshot_index: Arc<Mutex<crate::snapshot::SnapshotIndex>>,
    prune: bool,
    devnet: Option<Arc<DevnetKeys>>,
    work_updates: broadcast::Sender<()>,
    metrics: Arc<crate::metrics::NodeMetrics>,
    templates: Arc<Mutex<BTreeMap<Address, CachedTemplate>>>,
    /// Budget of template builds (tokens, last refill).
    build_budget: Arc<Mutex<TemplateBudget>>,
}

impl Shared {
    /// Wraps a node.
    #[must_use]
    pub fn new(node: Node, p2p: Option<mpsc::Sender<Command>>) -> Shared {
        let chain_id = node.chain.chain_id();
        Shared {
            node: Arc::new(Mutex::new(node)),
            tips: broadcast::channel(64).0,
            p2p,
            peers: Arc::new(AtomicUsize::new(0)),
            chain_id,
            snapshots: None,
            snapshot_interval: SNAPSHOT_INTERVAL,
            snapshot_index: Arc::new(Mutex::new(crate::snapshot::SnapshotIndex::default())),
            prune: false,
            devnet: None,
            work_updates: broadcast::channel(16).0,
            metrics: Arc::new(crate::metrics::NodeMetrics::default()),
            templates: Arc::new(Mutex::new(BTreeMap::new())),
            build_budget: Arc::new(Mutex::new(TemplateBudget {
                milli: TEMPLATE_BUILD_BURST * 1000,
                at: Instant::now(),
                burst: TEMPLATE_BUILD_BURST,
                every_ms: millis(TEMPLATE_BUILD_EVERY).max(1),
            })),
        }
    }

    /// Takes one template build from the budget; false when the budget is spent.
    fn take_template_build(&self) -> bool {
        let Ok(mut budget) = self.build_budget.lock() else { return false };
        let now = Instant::now();
        let elapsed_ms = millis(now.saturating_duration_since(budget.at));
        budget.milli = budget.milli.saturating_add(elapsed_ms.saturating_mul(1000) / budget.every_ms).min(budget.burst * 1000);
        budget.at = now;
        if budget.milli >= 1000 {
            budget.milli -= 1000;
            true
        } else {
            false
        }
    }

    /// Sets the budget of template builds: a burst, then one more every `every` (tests that build many templates in a row).
    #[cfg(test)]
    pub(crate) fn set_template_budget(&self, burst: u64, every: Duration) {
        if let Ok(mut b) = self.build_budget.lock() {
            *b = TemplateBudget { milli: burst * 1000, at: Instant::now(), burst, every_ms: millis(every).max(1) };
        }
    }

    /// Replays a share, keeps it for its round and gossips it (ADR 0139), for a share that comes from our own RPC. The replay (about 10 ms)
    /// runs outside the node lock.
    pub fn take_share(&self, leaf: ShareLeaf) -> Result<ShareStatus, BlockError> {
        self.take_share_with(leaf, true)
    }

    /// As `take_share`; `gossip` says whether the node publishes the share itself. A share that came from the network is not published again:
    /// the swarm relays it when the node reports it valid, and a second publish of a message it already has only makes the library warn
    /// ("Not publishing a message that has already been published"), once per share on every relaying node (rehearsal 2, 2026-12-17).
    pub fn take_share_with(&self, leaf: ShareLeaf, gossip: bool) -> Result<ShareStatus, BlockError> {
        let asked = Instant::now();
        let (round, replay, chain_id) = {
            let node = self.node.lock().map_err(|_| BlockError::Shares("node lock poisoned"))?;
            if asked.elapsed() > SLOW_OP {
                tracing::warn!(waited_ms = millis(asked.elapsed()), "a share waited for the node lock");
            }
            (node.round_of_share(&leaf)?, node.chain.replay(), node.chain.chain_id())
        };
        let replayed = Instant::now();
        let checked = check_share(chain_id, &round, &leaf, replay.as_ref());
        if replayed.elapsed() > SLOW_OP {
            tracing::warn!(replay_ms = millis(replayed.elapsed()), "slow share replay");
        }
        checked?;
        let bytes = encode(&leaf)?;
        let status = self.node.lock().map_err(|_| BlockError::Shares("node lock poisoned"))?.keep_share(&round, leaf);
        if let ShareStatus::Kept { closed_round } = status {
            if gossip {
                self.publish(Command::PublishShare(bytes));
            }
            if closed_round {
                // The next template pays one more share.
                let _ = self.work_updates.send(());
            }
        }
        Ok(status)
    }

    /// The template handed to `miner` a moment ago, while the tip and the pool of paid shares are still the same.
    fn reuse_template(&self, miner: &Address, tip: Hash, paid_pool: usize) -> Option<TemplateInfo> {
        let cache = self.templates.lock().ok()?;
        let c = cache.get(miner)?;
        (c.tip == tip && c.paid_pool == paid_pool && c.at.elapsed() < TEMPLATE_REUSE).then(|| c.info.clone())
    }

    /// Remembers the template built for `miner`; the entries of other tips are dropped.
    fn keep_template(&self, miner: Address, tip: Hash, paid_pool: usize, info: &TemplateInfo) {
        if let Ok(mut cache) = self.templates.lock() {
            cache.retain(|_, c| c.tip == tip);
            if cache.len() >= TEMPLATE_CACHE_CAP {
                cache.clear();
            }
            cache.insert(miner, CachedTemplate { at: Instant::now(), tip, paid_pool, info: info.clone() });
        }
    }

    /// Miner addresses holding a cached template (tests).
    #[cfg(test)]
    #[cfg_attr(not(feature = "devnet"), allow(dead_code, reason = "used by the devnet-gated tests only"))]
    pub(crate) fn cached_templates(&self) -> usize {
        self.templates.lock().map_or(0, |c| c.len())
    }

    /// Replaces the engines that replay attempts (tests and tools; a running node uses the reference simulators).
    pub fn use_replay(&self, replay: Arc<dyn swanomaly_state::replay::AttemptReplay>) {
        if let Ok(mut node) = self.node.lock() {
            node.chain.set_replay(replay);
        }
    }

    /// Replaces the trainer of the model step (tests and tools; a running node trains with the integer model of the AI tables).
    pub fn use_trainer(&self, trainer: Arc<dyn swanomaly_state::train::ModelTrainer>) {
        if let Ok(mut node) = self.node.lock() {
            node.chain.set_trainer(trainer);
        }
    }

    /// Snapshot interval in blocks (policy, A.8; 10,000 by default).
    #[must_use]
    pub fn with_snapshot_interval(mut self, every: u64) -> Shared {
        self.snapshot_interval = every.max(1);
        self
    }

    /// Answers the snapshot requests of fast-syncing peers (§6.18), off the chain lock.
    async fn serve_snapshot(&self, request: SyncRequest) -> Option<SyncResponse> {
        let dir = self.snapshots.clone()?;
        let index = Arc::clone(&self.snapshot_index);
        tokio::task::spawn_blocking(move || match request {
            SyncRequest::SnapshotList => {
                Some(SyncResponse::Snapshots(index.lock().map_or_default(|mut i| i.offers(&dir))))
            }
            SyncRequest::SnapshotChunk { height, index: chunk } => {
                let data = crate::snapshot::read_chunk(&dir.join(format!("{height}.snap")), chunk).unwrap_or_default();
                Some(SyncResponse::Chunk { height, index: chunk, data })
            }
            _ => None,
        })
        .await
        .ok()
        .flatten()
    }

    /// The node's metric counters.
    #[must_use]
    pub fn metrics(&self) -> &crate::metrics::NodeMetrics {
        &self.metrics
    }

    /// Connected peer count.
    #[must_use]
    pub fn peer_count(&self) -> &AtomicUsize {
        &self.peers
    }

    /// Public chain facts for a metrics scrape (`None` if the node lock is poisoned).
    #[must_use]
    pub fn snapshot_for_metrics(&self) -> Option<crate::metrics::Snapshot> {
        let node = self.node.lock().ok()?;
        let tip = node.chain.tip_hash();
        let tip_timestamp = node.chain.header(&tip).map_or(0, |h| h.timestamp);
        let int = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        Some(crate::metrics::Snapshot {
            height: int(node.chain.height()),
            tip_timestamp: int(tip_timestamp),
            mempool_transactions: i64::try_from(node.mempool.len()).unwrap_or(i64::MAX),
            mempool_bytes: i64::try_from(node.mempool.bytes()).unwrap_or(i64::MAX),
        })
    }

    /// Devnet keys: the node then produces blocks itself (devnet only).
    #[must_use]
    pub fn with_devnet(mut self, keys: Arc<DevnetKeys>) -> Shared {
        self.devnet = Some(keys);
        self
    }

    /// Writes a snapshot every snapshot interval (10,000 blocks by default) into `snapshots` and, in pruned mode, keeps only the
    /// last 10,000 block bodies (§6.18).
    #[must_use]
    pub fn with_storage(mut self, snapshots: PathBuf, prune: bool) -> Shared {
        self.snapshots = Some(snapshots);
        self.prune = prune;
        self
    }

    fn storage_upkeep(&self, node: &mut Node, height: u64) {
        if self.prune
            && height.is_multiple_of(1_000)
            && let Err(e) = node.chain.prune_bodies(PRUNED_BODIES)
        {
            tracing::error!(error = %e, "pruning failed");
        }
        if let Some(dir) = &self.snapshots
            && height.is_multiple_of(self.snapshot_interval)
        {
            match crate::snapshot::Snapshot::of(&node.chain).write(dir) {
                Ok(path) => tracing::info!(height, path = %path.display(), "state snapshot written"),
                Err(e) => tracing::error!(error = %e, "snapshot failed"),
            }
        }
    }

    pub(crate) fn lock(&self) -> Result<MutexGuard<'_, Node>, RpcError> {
        let asked = Instant::now();
        let guard = self.node.lock().map_err(|_| RpcError::internal("node lock poisoned"))?;
        if asked.elapsed() > SLOW_OP {
            tracing::warn!(waited_ms = millis(asked.elapsed()), "waited for the node lock");
        }
        Ok(guard)
    }

    fn publish(&self, command: Command) {
        if let Some(p2p) = &self.p2p {
            let _ = p2p.try_send(command);
        }
    }

    /// Accepts a block from any source; announces new tips and gossips locally produced or
    /// RPC-submitted blocks.
    pub fn accept(&self, block: Block, gossip: bool) -> Result<Accepted, ChainError> {
        let bytes = gossip.then(|| crate::compact::encode_gossip(&block));
        let outcome = {
            let mut node = self.node.lock().map_err(|_| ChainError::NotInitialised)?;
            let held = Instant::now();
            let outcome = node.accept_block(block, now());
            if held.elapsed() > SLOW_OP {
                let what = outcome.as_ref().map_or_else(|e| format!("rejected: {e}"), label);
                tracing::warn!(held_ms = millis(held.elapsed()), outcome = %what, "slow block acceptance");
            }
            self.metrics.record(&outcome);
            let outcome = outcome?;
            if let Accepted::Extended { height, .. } | Accepted::Reorganised { height, .. } = &outcome {
                self.storage_upkeep(&mut node, *height);
            }
            outcome
        };
        if let Accepted::Extended { hash, height } | Accepted::Reorganised { hash, height, .. } = &outcome {
            let _ = self.tips.send(TipEvent { height: *height, hash: *hash });
            if let Some(b) = bytes {
                self.publish(Command::PublishBlock(b));
            }
        } else if let (Accepted::SideChain { .. }, Some(b)) = (&outcome, bytes) {
            // A valid block of a competing branch that is not yet heavier than ours is still gossiped: a peer that is on the other
            // branch needs it to reach the heavier branch one block later (a chain stall repaired by hand on 2026-12-14 had to be
            // submitted to every node separately because the first block of the repair was a side-chain block and was kept back).
            self.publish(Command::PublishBlock(b));
        }
        Ok(outcome)
    }
}

fn label(a: &Accepted) -> String {
    match a {
        Accepted::Extended { .. } => "extended",
        Accepted::Reorganised { .. } => "reorganised",
        Accepted::SideChain { .. } => "side_chain",
        Accepted::AlreadyKnown => "already_known",
        Accepted::Orphan { .. } => "orphan",
    }
    .into()
}

fn resolve(chain: &Chain, id: BlockId) -> Option<Hash> {
    match id {
        BlockId::Hash(h) => chain.header(&h).map(|_| h),
        BlockId::Height(h) => chain.hash_at(h),
        BlockId::Tip => Some(chain.tip_hash()),
    }
}

impl Backend for Shared {
    fn chain_id(&self) -> u32 {
        self.chain_id
    }

    fn block(&self, id: BlockId) -> Result<Option<(Hash, Block)>, RpcError> {
        let node = self.lock()?;
        let Some(hash) = resolve(&node.chain, id) else { return Ok(None) };
        Ok(node.chain.block(&hash).map_err(|e| RpcError::internal(e.to_string()))?.map(|b| (hash, b)))
    }

    fn header(&self, id: BlockId) -> Result<Option<(Hash, BlockHeader)>, RpcError> {
        let node = self.lock()?;
        Ok(resolve(&node.chain, id).and_then(|h| node.chain.header(&h).map(|hd| (h, hd.clone()))))
    }

    fn account(&self, address: &Address) -> Result<AccountInfo, RpcError> {
        let node = self.lock()?;
        let overlay = Overlay::new(node.chain.store());
        let account = overlay.account(address).map_err(|e| RpcError::internal(e.to_string()))?;
        let spendable = overlay
            .spendable(address, &account, node.chain.height() + 1, false)
            .map_err(|e| RpcError::internal(e.to_string()))?;
        Ok(AccountInfo { account, spendable })
    }

    fn tokenomics(&self) -> Result<swanomaly_primitives::state::TokenomicsSnapshot, RpcError> {
        let node = self.lock()?;
        swanomaly_state::tokenomics::snapshot(node.chain.store()).map_err(|e| RpcError::internal(e.to_string()))
    }

    fn balance_at(&self, address: &Address, height: u64) -> Result<Option<u64>, RpcError> {
        let node = self.lock()?;
        node.chain.balance_after(address, height).map_err(|e| RpcError::internal(e.to_string()))
    }

    fn send_transaction(&self, tx: SignedTransaction) -> Result<Hash, RpcError> {
        let bytes = encode(&tx).map_err(|_| RpcError::internal("encoding"))?;
        let id = {
            let mut guard = self.lock()?;
            let Node { chain, mempool, .. } = &mut *guard;
            let view = StoreView { store: chain.store(), next_height: chain.height() + 1 };
            mempool.insert(tx, &view).map_err(|e| RpcError::rejected(e.to_string()))?.0
        };
        self.publish(Command::PublishTransaction(bytes));
        Ok(id)
    }

    fn template(&self, miner: Address) -> Result<TemplateInfo, RpcError> {
        // The lock is taken first on purpose: the miners that wait for it behind one that builds the same template find it
        // in the cache when their turn comes, so a burst of streams costs one build per miner, not one per stream.
        let mut node = self.lock()?;
        let tip = node.chain.tip_hash();
        let paid_pool = node.closed_round_pool();
        if let Some(info) = self.reuse_template(&miner, tip, paid_pool) {
            return Ok(info);
        }
        if !self.take_template_build() {
            return Err(RpcError { code: swanomaly_rpc::codes::RATE_LIMITED, message: "too many templates for new addresses: try again in a few seconds".into() });
        }
        let built = Instant::now();
        let (a, share_payouts) =
            node.template_and_shares(miner, now()).map_err(|e| RpcError::internal(e.to_string()))?;
        node.drop_refused(&a);
        if built.elapsed() > SLOW_OP {
            tracing::warn!(held_ms = millis(built.elapsed()), paid_shares = share_payouts.len(), "slow template build");
        }
        let info = TemplateInfo {
            hash_bits: a.template.difficulty_bits - a.template.rarity_bits,
            template: a.template,
            transactions: a.executed.transactions,
            share_payouts,
        };
        self.keep_template(miner, tip, paid_pool, &info);
        Ok(info)
    }

    fn submit_share(&self, share: ShareLeaf) -> Result<(Hash, String), RpcError> {
        let commitment = share.commitment().map_err(|_| RpcError::params("share does not encode"))?;
        let status = self.take_share(share).map_err(|e| RpcError::rejected(e.to_string()))?;
        let label = match status {
            ShareStatus::Kept { .. } => "kept",
            ShareStatus::Duplicate => "already_known",
            ShareStatus::Stale => "stale",
            ShareStatus::RoundFull => "round_full",
        };
        Ok((commitment, label.into()))
    }

    fn submit_block(&self, block: Block) -> Result<(Hash, String), RpcError> {
        let hash = block.header.hash().map_err(|_| RpcError::params("block does not encode"))?;
        let outcome = self.accept(block, true).map_err(|e| RpcError::rejected(e.to_string()))?;
        Ok((hash, label(&outcome)))
    }

    fn registry(&self) -> Result<Vec<TableState>, RpcError> {
        let node = self.lock()?;
        Overlay::new(node.chain.store()).tables().map_err(|e| RpcError::internal(e.to_string()))
    }

    fn sponsorships(&self) -> Result<Vec<swanomaly_primitives::state::Sponsorship>, RpcError> {
        let node = self.lock()?;
        let mut out = Overlay::new(node.chain.store())
            .sponsorships()
            .map_err(|e| RpcError::internal(e.to_string()))?;
        out.sort_by_key(|s| s.id);
        Ok(out)
    }

    fn difficulty(&self) -> Result<DifficultyInfo, RpcError> {
        let node = self.lock()?;
        // The difficulty a template made now carries (ADR 0151).
        let e = node
            .chain
            .expected_next_at(now().max(node.chain.next_min_timestamp()))
            .map_err(|e| RpcError::internal(e.to_string()))?;
        Ok(DifficultyInfo {
            height: node.chain.height() + 1,
            table_id: e.table_id,
            difficulty_bits: e.difficulty_bits,
            rarity_bits: e.rarity_bits,
            calibration_extension_alert: e.calibration_extension_alert,
        })
    }

    fn draw(&self) -> Result<DrawInfo, RpcError> {
        let node = self.lock()?;
        let normal = node.chain.expected_next().map_err(|e| RpcError::internal(e.to_string()))?;
        let candidates =
            Overlay::new(node.chain.store()).draw_candidates().map_err(|e| RpcError::internal(e.to_string()))?;
        Ok(DrawInfo {
            height: node.chain.height() + 1,
            table_id: normal.table_id,
            total_weight: candidates.iter().map(|c| c.weight).sum(),
            active_tables: candidates.len(),
        })
    }

    fn model(&self, table_id: u32) -> Result<serde_json::Value, RpcError> {
        let node = self.lock()?;
        let internal = |e: swanomaly_state::StateError| RpcError::internal(e.to_string());
        let overlay = Overlay::new(node.chain.store());
        let model =
            overlay.model(table_id).map_err(internal)?.ok_or_else(|| RpcError::params("this table has no model"))?;
        let held = overlay.heldout(table_id).map_err(internal)?;
        let start = overlay.training_params().map_err(internal)?.map(|t| t.start_height);
        let frozen = held.as_ref().and_then(|h| h.frozen).map(|f| {
            serde_json::json!({
                "window": f.window, "first_version": f.first_version, "model_version": f.model_version,
                "score_num": f.score_num.to_string(), "baseline_num": f.baseline_num.to_string(), "n": f.n,
            })
        });
        let window = held.map(|h| {
            serde_json::json!({
                "window": h.window, "first_version": h.first_version,
                "score_num": h.score_num.to_string(), "baseline_num": h.baseline_num.to_string(), "n": h.n,
            })
        });
        Ok(serde_json::json!({
            "height": node.chain.height(),
            "table_id": table_id,
            "training_start_height": start,
            "task_version": model.task_version,
            "version": model.version,
            "dim": model.dim,
            "hidden": model.hidden,
            "k": model.params.k,
            "h": model.params.h,
            "lr_q16": model.params.lr_q16,
            "clip": model.params.clip,
            "baseline_q16": model.params.baseline_q16,
            "weights": model.weights,
            "model_hash": crate::train::model_hash(model.dim, model.hidden, &model.weights).map(hex::encode),
            "open_window": window,
            "last_frozen_window": frozen,
        }))
    }

    fn network(&self) -> Result<NetworkInfo, RpcError> {
        let node = self.lock()?;
        Ok(NetworkInfo {
            chain_id: self.chain_id,
            genesis_hash: node.chain.genesis_hash(),
            height: node.chain.height(),
            tip: node.chain.tip_hash(),
            peers: self.peers.load(Ordering::Relaxed),
            mempool_transactions: node.mempool.len(),
            mempool_bytes: node.mempool.bytes(),
        })
    }

    fn subscribe_work_updates(&self) -> broadcast::Receiver<()> {
        self.work_updates.subscribe()
    }

    fn subscribe_tips(&self) -> broadcast::Receiver<TipEvent> {
        self.tips.subscribe()
    }

    fn pending_reorg(&self) -> Result<Option<(Hash, u64)>, RpcError> {
        Ok(self.lock()?.chain.pending_reorg())
    }

    fn confirm_reorg(&self, tip: Hash) -> Result<(Hash, String), RpcError> {
        let outcome = {
            let mut node = self.lock()?;
            let outcome = node.chain.confirm_reorg(&tip, now()).map_err(|e| RpcError::rejected(e.to_string()))?;
            let Node { chain, mempool, .. } = &mut *node;
            let view = StoreView { store: chain.store(), next_height: chain.height() + 1 };
            mempool.on_block(&[], &view);
            outcome
        };
        if let Accepted::Reorganised { hash, height, .. } = &outcome {
            let _ = self.tips.send(TipEvent { height: *height, hash: *hash });
        }
        Ok((tip, label(&outcome)))
    }
}

/// How the node runs.
pub struct NodeConfig {
    /// Data directory.
    pub data_dir: PathBuf,
    /// Genesis for an empty database (devnet), checked against a populated one.
    pub genesis: Option<Genesis>,
    /// JSON-RPC listen address.
    pub rpc: Option<std::net::SocketAddr>,
    /// gRPC listen address.
    pub grpc: Option<std::net::SocketAddr>,
    /// Reverse proxies whose `x-forwarded-for` the gRPC rate limit believes; none: the peer is the client (review finding A-1).
    pub trusted_proxies: swanomaly_rpc::TrustedProxies,
    /// Prometheus metrics listen address (loopback or `WireGuard` only; `deploy/monitoring`).
    pub metrics: Option<std::net::SocketAddr>,
    /// P2P listen addresses.
    pub p2p_listen: Vec<Multiaddr>,
    /// Bootnodes.
    pub bootnodes: Vec<Multiaddr>,
    /// DNS seed domains, queried when no boot node is known (§6.17); `None` uses the network's.
    pub dns_seeds: Option<Vec<String>>,
    /// IP-to-AS map file for outbound diversity (§6.17).
    pub asmap: Option<PathBuf>,
    /// Fast sync to this trusted block from a peer's snapshot (§6.18).
    pub fast_sync: Option<crate::fast_sync::Checkpoint>,
    /// Blocks between state snapshots (policy, A.8).
    pub snapshot_interval: u64,
    /// Devnet keys: the node produces blocks itself (needs `produce_every`).
    pub devnet: Option<Arc<DevnetKeys>>,
    /// Devnet producer interval (needs `devnet`).
    pub produce_every: Option<Duration>,
    /// Devnet: tables the simulated miner leaves to real miners (for example 1011, ATM-11).
    pub leave_to_miners: Vec<u32>,
    /// Devnet: block timestamps follow the 120 s schedule instead of the wall clock (see [`Node::schedule_time`]).
    pub schedule_time: bool,
    /// Deepest reorganisation accepted without the operator (policy, A.3).
    pub reorg_guard: u64,
    /// Pruned mode: keep the last 10,000 block bodies (§6.18).
    pub prune: bool,
}

/// The node's p2p identity: read from `path`, or created there readable by its owner only and written whole or not at all (review 2026-12-19,
/// L3: it was written with the default permissions, and a crash during the write left a cut file that stopped the next start).
pub(crate) fn load_identity(path: &std::path::Path) -> anyhow::Result<Keypair> {
    if let Ok(bytes) = std::fs::read(path) {
        restrict_to_owner(path);
        return Keypair::from_protobuf_encoding(&bytes).map_err(|e| anyhow::anyhow!("p2p identity: {e}"));
    }
    let k = Keypair::generate_ed25519();
    write_private(path, &k.to_protobuf_encoding().map_err(|e| anyhow::anyhow!("p2p identity: {e}"))?)?;
    Ok(k)
}

/// Shortest admin token accepted from an existing file, in characters (a token this node creates is 64 hex characters).
const MIN_ADMIN_TOKEN_LEN: usize = 32;

/// The admin bearer token, created on first start (32 random bytes, hex), readable by the owner only. A file that is empty or holds a
/// shorter token (a `touch`, a crash between creating and filling it) is not used as the token, because an empty token would open the
/// admin service to anyone who can reach the port: it is replaced by a fresh one (review 2026-12-19, L-7).
fn load_admin_token(path: &std::path::Path) -> anyhow::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let token = text.trim();
            if token.len() >= MIN_ADMIN_TOKEN_LEN {
                restrict_to_owner(path);
                return Ok(token.to_owned());
            }
            tracing::warn!(path = %path.display(), "the admin token file is empty or too short: creating a new token");
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.kind() == std::io::ErrorKind::InvalidData => {}
        Err(e) => return Err(e.into()),
    }
    let mut bytes = [0u8; 32];
    rand::RngExt::fill(&mut rand::rng(), &mut bytes);
    let token = hex::encode(bytes);
    write_private(path, token.as_bytes())?;
    Ok(token)
}

/// Writes a file that only its owner can read, from its first byte: the file is created with mode 0600 (not made private after the
/// write), filled and synced under a temporary name, and then moved into place, so a crash leaves either the old file or the whole new one.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let tmp = path.with_file_name(name);
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)
}

/// Takes group and other permissions off a token file that an older version or an operator made wider.
fn restrict_to_owner(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn sync_blocks(chain: &Chain, from: u64, count: u32) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut bytes = 0usize;
    for h in from..from.saturating_add(u64::from(count.min(SYNC_MAX_BLOCKS))) {
        let Some(hash) = chain.hash_at(h) else { break };
        let Ok(Some(block)) = chain.block(&hash) else { break };
        let Ok(raw) = encode(&block) else { break };
        bytes += raw.len();
        if bytes > SYNC_MAX_BYTES && !out.is_empty() {
            break;
        }
        out.push(raw);
    }
    out
}

/// Body requests of one batch, and batches in flight (parallel body download, §6.17).
const BODY_BATCH: usize = 16;
const BODY_BATCHES_IN_FLIGHT: usize = 8;
/// A body request unanswered for this long goes back to the queue.
const BODY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// A peer's headers do not link to our chain (a fork): the node asks again from this many blocks below its tip, then from twice as many,
/// and so on up to the deep-reorganisation guard (720 blocks) and never past it, until the headers link. One request per step, answers of up
/// to `SYNC_MAX_HEADERS` headers. (Until 2026-12-18 the fallback asked for 32 blocks starting 64 below the tip: the window ended 32 blocks
/// below the tip and a fork of any depth was never fetched, so on 2026-12-14 the nodes did not follow the repaired chain.)
const FORK_LOOKBACK: u64 = 16;
/// Period of the sync tick: stale body requests go back to the queue, and every idle node asks each peer for its status, so that a node that
/// missed the gossip of a block still finds out that a peer is ahead (a shorter period in the unit tests).
#[cfg(not(test))]
const SYNC_TICK: Duration = Duration::from_secs(15);
#[cfg(test)]
const SYNC_TICK: Duration = Duration::from_secs(1);
/// A peer that answered a body request with nothing (it does not hold those blocks: a node that was fast-synced or pruned) or that did not answer
/// at all is not asked for bodies again for this long, unless no other peer is left. Without it a node syncing from genesis kept asking such a peer
/// one body batch in every few, each lost batch costing `BODY_TIMEOUT` (drill of 2026-12-20: 137 blocks were not downloaded in ten minutes with
/// one fast-synced peer among three).
const COLD_PEER: Duration = Duration::from_secs(300);
/// A sync with a peer that has been quiet for this long (no body in flight) is dropped, so that a lost answer cannot block syncing for good.
const SYNC_STALE: Duration = Duration::from_secs(60);

/// Network-side state of the node: connected peers and the headers-first sync (§6.17).
#[derive(Debug, Default)]
pub struct NetState {
    peers: std::collections::BTreeSet<swanomaly_p2p::PeerId>,
    sync_peer: Option<swanomaly_p2p::PeerId>,
    target: u64,
    queue: std::collections::VecDeque<(u64, Hash)>,
    requested: std::collections::BTreeMap<Hash, (u64, swanomaly_p2p::PeerId, std::time::Instant)>,
    pub(crate) received: std::collections::BTreeMap<u64, (Block, swanomaly_p2p::PeerId)>,
    next_peer: usize,
    /// How far below our tip the headers of the current sync were last asked (0: from our tip, the normal case).
    lookback: u64,
    /// When the current sync last asked its peer for headers.
    sync_since: Option<Instant>,
    /// When a downloaded block last connected to the chain: a sync that makes no progress for `SYNC_STALE` is dropped, whatever its queue holds.
    progress: Option<Instant>,
    /// For each peer, the (peer tip, our tip) pair of the last sync started from its status: the same pair is not tried twice, so that a
    /// peer whose branch cannot be adopted (beyond the guard, refused, not linking) is asked once and not at every tick.
    attempted: BTreeMap<swanomaly_p2p::PeerId, (Hash, Hash)>,
    /// What each peer has asked of us lately.
    budgets: PeerBudgets,
    /// Peers that could not serve the bodies we asked for, and when (see `COLD_PEER`).
    cold: BTreeMap<swanomaly_p2p::PeerId, Instant>,
}

impl NetState {
    pub(crate) fn idle(&self) -> bool {
        self.queue.is_empty() && self.requested.is_empty() && self.received.is_empty()
    }

    /// Puts unanswered body requests (of one peer, or stale ones) back at the front of the queue.
    fn requeue(&mut self, which: impl Fn(&swanomaly_p2p::PeerId, std::time::Instant) -> bool) {
        let back: Vec<(u64, Hash)> = self
            .requested
            .iter()
            .filter(|(_, (_, p, at))| which(p, *at))
            .map(|(hash, (h, _, _))| (*h, *hash))
            .collect();
        for (_, hash) in &back {
            self.requested.remove(hash);
        }
        let mut all: Vec<(u64, Hash)> = back.into_iter().chain(self.queue.drain(..)).collect();
        all.sort_unstable();
        all.dedup();
        self.queue = all.into();
    }

    /// Test helpers: set up a download in flight and read what the sync decided.
    #[cfg(test)]
    pub(crate) fn test_add_peer(&mut self, peer: swanomaly_p2p::PeerId) {
        self.peers.insert(peer);
    }
    #[cfg(test)]
    pub(crate) fn test_request(&mut self, height: u64, hash: Hash, peer: swanomaly_p2p::PeerId) {
        self.requested.insert(hash, (height, peer, Instant::now()));
    }
    #[cfg(test)]
    pub(crate) fn test_state(&mut self, peer: swanomaly_p2p::PeerId) -> (bool, usize, usize, Vec<swanomaly_p2p::PeerId>) {
        (self.cold.contains_key(&peer), self.queue.len(), self.requested.len(), self.body_peers())
    }

    /// Marks `peer` as unable to serve bodies for now and puts what we asked of it back in the queue.
    fn peer_has_no_bodies(&mut self, peer: swanomaly_p2p::PeerId) {
        self.cold.insert(peer, Instant::now());
        self.requeue(|p, _| *p == peer);
    }

    /// Whether a peer other than `peer` could be asked for bodies.
    fn has_other_warm_peer(&self, peer: swanomaly_p2p::PeerId) -> bool {
        self.peers.iter().any(|p| *p != peer && !self.cold.contains_key(p))
    }

    /// The peers to ask for bodies: those not marked cold; every peer when all are.
    fn body_peers(&mut self) -> Vec<swanomaly_p2p::PeerId> {
        let now = Instant::now();
        self.cold.retain(|_, at| now.duration_since(*at) < COLD_PEER);
        let warm: Vec<_> = self.peers.iter().copied().filter(|p| !self.cold.contains_key(p)).collect();
        if warm.is_empty() { self.peers.iter().copied().collect() } else { warm }
    }

    fn clear_transfers(&mut self) {
        self.queue.clear();
        self.requested.clear();
        self.received.clear();
    }

    fn reset(&mut self) {
        self.sync_peer = None;
        self.lookback = 0;
        self.sync_since = None;
        self.progress = None;
        self.clear_transfers();
    }
}

fn serve_headers(chain: &Chain, from: u64, count: u32) -> Vec<Vec<u8>> {
    (from..from.saturating_add(u64::from(count.min(SYNC_MAX_HEADERS))))
        .map_while(|h| chain.hash_at(h).and_then(|x| chain.header(&x)).and_then(|hd| encode(hd).ok()))
        .collect()
}

fn serve_by_hash(chain: &Chain, hashes: &[Hash]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut bytes = 0usize;
    for hash in hashes.iter().take(SYNC_MAX_BLOCKS as usize) {
        let Ok(Some(block)) = chain.block(hash) else { continue };
        let Ok(raw) = encode(&block) else { continue };
        bytes += raw.len();
        if bytes > SYNC_MAX_BYTES && !out.is_empty() {
            break;
        }
        out.push(raw);
    }
    out
}

/// Spreads queued body downloads over every connected peer.
async fn request_bodies(net: &mut NetState, commands: &mpsc::Sender<Command>) {
    while net.requested.len() < BODY_BATCH * BODY_BATCHES_IN_FLIGHT && !net.queue.is_empty() && !net.peers.is_empty() {
        let peers = net.body_peers();
        let peer = peers[net.next_peer % peers.len()];
        net.next_peer = net.next_peer.wrapping_add(1);
        let batch: Vec<(u64, Hash)> = (0..BODY_BATCH).map_while(|_| net.queue.pop_front()).collect();
        let now = std::time::Instant::now();
        for (h, hash) in &batch {
            net.requested.insert(*hash, (*h, peer, now));
        }
        let hashes = batch.iter().map(|(_, hash)| *hash).collect();
        let _ = commands.send(Command::Request { peer, request: SyncRequest::BlocksByHash { hashes } }).await;
    }
}

/// Asks `peer` for headers from `from_height` and makes it the sync peer.
/// The kind of a sync request, for the debug log.
fn request_kind(r: &SyncRequest) -> &'static str {
    match r {
        SyncRequest::Status => "status",
        SyncRequest::Blocks { .. } => "blocks",
        SyncRequest::Headers { .. } => "headers",
        SyncRequest::BlocksByHash { .. } => "blocks-by-hash",
        _ => "snapshot",
    }
}

/// The kind of a sync response, for the debug log.
fn response_kind(r: &SyncResponse) -> &'static str {
    match r {
        SyncResponse::Status { .. } => "status",
        SyncResponse::Blocks(_) => "blocks",
        SyncResponse::Headers(_) => "headers",
        _ => "snapshot",
    }
}

async fn ask_headers(
    net: &mut NetState,
    commands: &mpsc::Sender<Command>,
    peer: swanomaly_p2p::PeerId,
    from_height: u64,
) {
    net.sync_peer = Some(peer);
    net.sync_since = Some(Instant::now());
    tracing::debug!(%peer, from_height, "asking a peer for headers");
    let request = SyncRequest::Headers { from_height, count: SYNC_MAX_HEADERS };
    let _ = commands.send(Command::Request { peer, request }).await;
}

/// Connects downloaded bodies in height order. A body is connected once no body below it is still missing; the heights of a fork (at or
/// below our tip) are connected like any others, and the chain decides whether the branch is heavier.
///
/// Returns the peer to ban when a body is refused for its content: a body that goes with the header the sync verified is either right or the
/// sender's fault (review 2026-12-19, M2).
pub(crate) fn connect_ready(shared: &Shared, net: &mut NetState) -> Option<swanomaly_p2p::PeerId> {
    while let Some((&height, _)) = net.received.first_key_value() {
        let lowest_missing = net.queue.iter().map(|(h, _)| *h).chain(net.requested.values().map(|(h, _, _)| *h)).min();
        if lowest_missing.is_some_and(|missing| missing < height) {
            break;
        }
        let Some((block, sender)) = net.received.remove(&height) else { break };
        if let Err(e) = shared.accept(block, false) {
            tracing::warn!(error = %e, height, %sender, "block refused during sync");
            net.reset();
            return is_bad_body(&e).then_some(sender);
        }
        net.progress = Some(Instant::now());
    }
    None
}

/// Connects the downloaded bodies and bans the peer that sent a bad one (review 2026-12-19, M2).
async fn connect_and_ban(shared: &Shared, commands: &mpsc::Sender<Command>, net: &mut NetState) {
    if let Some(bad) = connect_ready(shared, net) {
        let _ = commands.send(Command::Ban(bad)).await;
    }
}

/// Whether a block that matched a verified header was refused for its content: false work, a body its header does not commit to, a transaction or
/// the payouts that are not valid. A refusal for the time, the parent or our own state is not the sender's fault.
fn is_bad_body(e: &ChainError) -> bool {
    is_false_proof(e) || matches!(e, ChainError::Invalid(BlockError::Transaction { .. } | BlockError::Shares(_)))
}

/// Validates a header batch cheaply (linkage, chain id, public ticket) and queues its bodies.
fn queue_headers(shared: &Shared, net: &mut NetState, raw: &[Vec<u8>]) -> bool {
    let Ok(node) = shared.lock() else { return false };
    let chain = &node.chain;
    let mut prev: Option<(u64, Hash)> = None;
    for bytes in raw {
        let Ok(header) = BlockHeader::try_from_slice(bytes) else { return false };
        let Ok(hash) = header.hash() else { return false };
        let linked = match prev {
            Some((h, p)) => header.height == h + 1 && header.prev_hash == p,
            None => chain.header(&header.prev_hash).is_some_and(|parent| parent.height + 1 == header.height),
        };
        let template_hash = header.template().hash().unwrap_or_default();
        let ticket = swanomaly_consensus::lottery::ticket(&header.trace_digest, &template_hash);
        if !linked
            || header.chain_id != chain.chain_id()
            || !(swanomaly_primitives::params::L_MIN..=swanomaly_primitives::params::L_MAX)
                .contains(&header.difficulty_bits)
            || !swanomaly_consensus::lottery::ticket_wins_block(&ticket, header.difficulty_bits, header.rarity_bits)
        {
            return false;
        }
        if chain.header(&hash).is_none() && !net.requested.contains_key(&hash) {
            net.queue.push_back((header.height, hash));
        }
        prev = Some((header.height, hash));
    }
    true
}

/// The answer to a peer's sync request. Snapshot requests are served off the chain lock.
/// Public for the fuzz harness (`swanomaly-fuzz`, ADR 0058).
pub async fn answer(shared: &Shared, request: SyncRequest) -> Option<SyncResponse> {
    if let SyncRequest::SnapshotList | SyncRequest::SnapshotChunk { .. } = request {
        let empty = match &request {
            SyncRequest::SnapshotChunk { height, index } => {
                SyncResponse::Chunk { height: *height, index: *index, data: Vec::new() }
            }
            _ => SyncResponse::Snapshots(Vec::new()),
        };
        return Some(shared.serve_snapshot(request).await.unwrap_or(empty));
    }
    let node = shared.lock().ok()?;
    Some(match request {
        SyncRequest::Status => SyncResponse::Status {
            genesis: node.chain.genesis_hash(),
            height: node.chain.height(),
            tip: node.chain.tip_hash(),
            tip_work: node.chain.tip_work().to_be_bytes::<32>(),
        },
        SyncRequest::Blocks { from_height, count } => {
            SyncResponse::Blocks(sync_blocks(&node.chain, from_height, count))
        }
        SyncRequest::Headers { from_height, count } => {
            SyncResponse::Headers(serve_headers(&node.chain, from_height, count))
        }
        SyncRequest::BlocksByHash { hashes } => SyncResponse::Blocks(serve_by_hash(&node.chain, &hashes)),
        SyncRequest::SnapshotList | SyncRequest::SnapshotChunk { .. } => return None,
    })
}

/// Whether a block was refused because the work or the header it shows is false, which an honest peer never sends: a winning attempt
/// that does not replay (not "engine": a missing table engine is our own gap), a ticket that misses the header's own target, or header
/// fields that differ from what the parent dictates (review F1, F3). A block refused for its time, its parent or a state it does not
/// reach is not held against the sender.
pub(crate) fn is_false_proof(e: &ChainError) -> bool {
    match e {
        ChainError::Invalid(BlockError::Replay(why)) => *why != "engine",
        ChainError::Invalid(BlockError::Ticket | BlockError::Header(_) | BlockError::TxRoot) => true,
        _ => false,
    }
}

/// Answers a peer's sync request within its budget (review 2026-12-19, M4).
async fn serve_request(
    shared: &Shared,
    commands: &mpsc::Sender<Command>,
    net: &mut NetState,
    id: u64,
    request: SyncRequest,
    peer: swanomaly_p2p::PeerId,
) {
    let (kind, asked) = (request_kind(&request), Instant::now());
    let response = match net.budgets.admit(peer, request_cost(&request), asked) {
        Admission::Serve => answer(shared, request).await,
        Admission::Refuse => empty_answer(&request),
        Admission::Ban => {
            tracing::warn!(%peer, "a peer keeps asking above its budget");
            let _ = commands.send(Command::Ban(peer)).await;
            empty_answer(&request)
        }
    };
    tracing::debug!(%peer, kind, answered = response.is_some(), took_ms = millis(asked.elapsed()), "sync request served");
    if let Some(response) = response {
        let _ = commands.send(Command::Respond { id, response }).await;
    }
}

/// Reacts to one network event.
#[allow(clippy::too_many_lines, reason = "one arm per network event")]
pub(crate) async fn on_p2p(shared: &Shared, commands: &mpsc::Sender<Command>, net: &mut NetState, event: Event) {
    match event {
        Event::Listening(addr) => tracing::info!(%addr, "p2p listening"),
        Event::Connected(peer) => {
            net.peers.insert(peer);
            shared.peers.store(net.peers.len(), Ordering::Relaxed);
            let _ = commands.send(Command::Request { peer, request: SyncRequest::Status }).await;
        }
        Event::Disconnected(peer) => {
            // The count is the set's size: a disconnect of a peer that was not counted (a second connection of the same peer) cannot make it
            // wrap round to a huge number (review 2026-12-19, L1).
            net.peers.remove(&peer);
            shared.peers.store(net.peers.len(), Ordering::Relaxed);
            net.attempted.remove(&peer);
            net.requeue(|p, _| *p == peer);
            if net.sync_peer == Some(peer) {
                net.sync_peer = None;
            }
            request_bodies(net, commands).await;
        }
        Event::Block { id, from, data } => {
            let block = match crate::compact::decode_gossip(&data) {
                Some(crate::compact::Gossip::Full(b)) => Some(b),
                Some(crate::compact::Gossip::Compact(c)) => {
                    let rebuilt = shared.lock().ok().and_then(|n| c.rebuild(|s| n.mempool.find_short(s)));
                    if rebuilt.is_none() {
                        // Missing transactions: fetch the full block from the sender, no penalty.
                        let _ = commands.send(Command::Ignore { id: id.clone(), from }).await;
                        if let Ok(hash) = c.header.hash() {
                            let request = SyncRequest::BlocksByHash { hashes: vec![hash] };
                            let _ = commands.send(Command::Request { peer: from, request }).await;
                        }
                        return;
                    }
                    rebuilt
                }
                None => None,
            };
            let verdict = match block {
                Some(block) => shared.accept(block, false),
                None => Err(ChainError::Invalid(BlockError::Encoding)),
            };
            let _ = commands.send(Command::Validate { id, from, accept: verdict.is_ok() }).await;
            match verdict {
                Err(ref e) if is_false_proof(e) => {
                    let _ = commands.send(Command::Ban(from)).await;
                }
                Ok(Accepted::Orphan { .. }) if net.idle() && net.sync_peer.is_none() => {
                    let from_height = shared.lock().map_or(1, |n| n.chain.height() + 1);
                    net.lookback = 0;
                    ask_headers(net, commands, from, from_height).await;
                }
                _ => {}
            }
        }
        Event::Transaction { id, from, data } => {
            let accept = SignedTransaction::try_from_slice(&data).is_ok_and(|tx| {
                shared.lock().is_ok_and(|mut guard| {
                    let Node { chain, mempool, .. } = &mut *guard;
                    let view = StoreView { store: chain.store(), next_height: chain.height() + 1 };
                    mempool.insert(tx, &view).is_ok()
                })
            });
            let _ = commands.send(Command::Validate { id, from, accept }).await;
        }
        Event::Share { id, from, data } => {
            let verdict = match ShareLeaf::try_from_slice(&data) {
                Ok(leaf) => {
                    // Replaying costs about 10 ms: keep it off the async threads.
                    let shared = shared.clone();
                    tokio::task::spawn_blocking(move || shared.take_share_with(leaf, false)).await.ok()
                }
                Err(_) => None,
            };
            match verdict {
                // A share is useful to others only if it was new to us; an old or early one is neither relayed nor punished.
                Some(Ok(ShareStatus::Kept { .. })) => {
                    let _ = commands.send(Command::Validate { id, from, accept: true }).await;
                }
                Some(
                    Ok(ShareStatus::Duplicate | ShareStatus::Stale | ShareStatus::RoundFull)
                    | Err(BlockError::Shares("not a round near the tip")),
                ) => {
                    let _ = commands.send(Command::Ignore { id, from }).await;
                }
                _ => {
                    let _ = commands.send(Command::Validate { id, from, accept: false }).await;
                }
            }
        }
        Event::Request { id, request, peer } => serve_request(shared, commands, net, id, request, peer).await,
        Event::Response { peer, response } => {
            tracing::debug!(%peer, kind = response_kind(&response), "sync response received");
            on_response(shared, commands, net, peer, response).await;
        }
        Event::RequestFailed { peer } => {
            tracing::debug!(%peer, "sync request failed");
            net.attempted.remove(&peer);
            net.peer_has_no_bodies(peer);
            if net.sync_peer == Some(peer) {
                net.sync_peer = None;
            }
        }
    }
}

#[allow(clippy::too_many_lines, reason = "one arm per sync response")]
pub(crate) async fn on_response(
    shared: &Shared,
    commands: &mpsc::Sender<Command>,
    net: &mut NetState,
    peer: swanomaly_p2p::PeerId,
    response: SyncResponse,
) {
    let Ok((genesis, ours, our_tip, our_work, guard)) = shared.lock().map(|n| {
        (n.chain.genesis_hash(), n.chain.height(), n.chain.tip_hash(), n.chain.tip_work(), n.chain.reorg_guard())
    }) else {
        return;
    };
    match response {
        SyncResponse::Status { genesis: g, .. } if g != genesis => {
            // A peer on another genesis is on another network: nothing it sends can ever apply, so drop it.
            tracing::warn!(%peer, "peer is on another genesis; disconnecting");
            let _ = commands.send(Command::Ban(peer)).await;
        }
        SyncResponse::Status { height, tip, tip_work, .. } => {
            net.target = net.target.max(height);
            let tried = net.attempted.get(&peer) == Some(&(tip, our_tip));
            // A peer is ahead when its branch has more work than ours, whatever its height: with a varying difficulty a branch of fewer
            // blocks can weigh more (§6.9). Equal work is not ahead (ties stay with the first seen branch).
            let ahead = U256::from_be_bytes(tip_work) > our_work;
            tracing::debug!(%peer, peer_height = height, our_height = ours, ahead, tried, idle = net.idle(), sync_peer = ?net.sync_peer, "status of a peer");
            if ahead && net.sync_peer.is_none() && net.idle() && !tried {
                net.attempted.insert(peer, (tip, our_tip));
                if height > ours {
                    net.lookback = 0;
                    ask_headers(net, commands, peer, ours + 1).await;
                } else {
                    // At our height or below it, with more work: its tip is on a fork. Ask from its tip; the step-back search that follows
                    // is measured from our tip like any other (the first step is the distance between the two tips).
                    net.lookback = ours - height;
                    ask_headers(net, commands, peer, height.max(1)).await;
                }
            }
        }
        SyncResponse::Headers(headers) => {
            if net.sync_peer != Some(peer) {
                return;
            }
            let mut waiting = false;
            if headers.is_empty() {
                net.sync_peer = None;
            } else if queue_headers(shared, net, &headers) {
                net.lookback = 0;
            } else {
                // Not linked to our chain: the peer is on another branch that forked below our tip. Look further back, step by step, up to
                // the guard: past it a reorganisation is refused anyway and waits for the operator (§6.9).
                net.clear_transfers();
                let furthest = guard.min(ours);
                if net.lookback >= furthest {
                    tracing::warn!(%peer, lookback = net.lookback, "the headers of the peer never link to our chain within the guard; not following it");
                    net.reset();
                } else {
                    let lookback = net.lookback.saturating_mul(2).max(FORK_LOOKBACK).min(furthest);
                    tracing::debug!(%peer, lookback, "header batch does not link; looking further back");
                    net.lookback = lookback;
                    ask_headers(net, commands, peer, (ours - lookback).max(1)).await;
                    waiting = true;
                }
            }
            request_bodies(net, commands).await;
            if net.idle() && !waiting {
                net.sync_peer = None;
            }
        }
        SyncResponse::Blocks(blocks) => {
            let mut orphan = false;
            if blocks.is_empty() && net.requested.values().any(|(_, p, _)| *p == peer) && net.has_other_warm_peer(peer) {
                // Asked for bodies, it sent none: it does not hold them (or it is throttling us). With another peer to ask, ask the others, now and
                // for the next minutes; with none, wait for the body timeout as before (asking the same peer again at once would only be refused).
                tracing::debug!(%peer, "a peer sent no body of those asked; asking the others");
                net.peer_has_no_bodies(peer);
            }
            // Blocks nobody asked for: a few are normal (the peer's tip), more are not, and each costs a check. At most a batch is looked at.
            let mut unasked = 0usize;
            for raw in blocks {
                let Ok(block) = Block::try_from_slice(&raw) else { continue };
                let Ok(hash) = block.header.hash() else { continue };
                if let Some((h, _, _)) = net.requested.remove(&hash) {
                    net.received.insert(h, (block, peer));
                } else {
                    unasked += 1;
                    if unasked > swanomaly_p2p::SYNC_MAX_BLOCKS as usize {
                        break;
                    }
                    match shared.accept(block, false) {
                        Ok(Accepted::Orphan { .. }) => orphan = true,
                        Ok(_) => {}
                        Err(e) => {
                            tracing::warn!(%peer, error = %e, "invalid block from peer");
                            // Work that does not replay, a ticket that misses its own target: an honest peer never sends it (review 2026-12-19, H1).
                            if is_false_proof(&e) {
                                let _ = commands.send(Command::Ban(peer)).await;
                                break;
                            }
                        }
                    }
                }
            }
            connect_and_ban(shared, commands, net).await;
            request_bodies(net, commands).await;
            let height = shared.lock().map_or(ours, |n| n.chain.height());
            if orphan && net.idle() && net.sync_peer.is_none() {
                // A block of the peer whose parent we do not know: find the fork point with that peer's headers.
                net.lookback = 0;
                ask_headers(net, commands, peer, height + 1).await;
            } else if net.idle()
                && height < net.target
                && let Some(p) = net.sync_peer
            {
                ask_headers(net, commands, p, height + 1).await;
            } else if net.idle() {
                net.sync_peer = None;
            }
        }
        // Only a fast-syncing node asks for snapshots (fast_sync.rs).
        SyncResponse::Snapshots(_) | SyncResponse::Chunk { .. } => {}
    }
}

/// The periodic work of the sync loop. An idle node (no sync in flight) asks every peer for its status, one request per peer per tick, and
/// follows a peer that is ahead exactly as it does on connection: this is how a node that missed the gossip of a block, or of the block that
/// made a branch heavier, catches up without waiting for the next block or a reconnection.
async fn on_sync_tick(net: &mut NetState, commands: &mpsc::Sender<Command>) {
    let now = Instant::now();
    net.requeue(|_, at| now.duration_since(at) > BODY_TIMEOUT);
    // A sync that has not moved for SYNC_STALE is dropped, also when hashes are still queued: a peer can show a header that nobody serves, and that
    // hash would otherwise keep the node from ever being idle again (review 2026-12-19, H3). The peer's pair (tip, our tip) is in `attempted`, so it
    // is not followed again until one of the two changes.
    let last_move = net.sync_since.into_iter().chain(net.progress).max();
    if (net.sync_peer.is_some() || !net.idle()) && last_move.is_some_and(|at| now.duration_since(at) > SYNC_STALE) {
        net.reset();
    }
    request_bodies(net, commands).await;
    tracing::debug!(
        peers = net.peers.len(),
        sync_peer = ?net.sync_peer,
        queue = net.queue.len(),
        requested = net.requested.len(),
        received = net.received.len(),
        target = net.target,
        "sync tick"
    );
    if net.sync_peer.is_none() && net.idle() {
        for peer in net.peers.iter().copied().collect::<Vec<_>>() {
            let _ = commands.send(Command::Request { peer, request: SyncRequest::Status }).await;
        }
    }
}

/// Produces one devnet block on the tip.
#[cfg(feature = "devnet")]
pub fn produce_block(shared: &Shared, keys: &DevnetKeys, rng: &mut StdRng) -> anyhow::Result<Accepted> {
    produce_block_at(shared, keys, rng, now())
}

/// Produces one devnet block on the tip with a chosen timestamp (tests and tools that keep the
/// chain on its 120 s schedule, independent of the wall clock).
#[cfg(feature = "devnet")]
pub fn produce_block_at(
    shared: &Shared,
    keys: &DevnetKeys,
    rng: &mut StdRng,
    timestamp: u64,
) -> anyhow::Result<Accepted> {
    produce(shared, keys, rng, &[], timestamp)?.ok_or_else(|| anyhow::anyhow!("no block produced"))
}

/// Produces one devnet block on the tip, unless the drawn table is one of `leave` (tables real
/// miners mine on this devnet): then it returns `None` and the height waits for them.
#[cfg(feature = "devnet")]
pub fn produce_block_unless(
    shared: &Shared,
    keys: &DevnetKeys,
    rng: &mut StdRng,
    leave: &[u32],
) -> anyhow::Result<Option<Accepted>> {
    produce(shared, keys, rng, leave, now())
}

/// Builds and mines the next block of the tip as a node would whose model trainer is `trainer`, without accepting it and without
/// leaving the trainer in place (fuzzing and network simulation: a block with a wrong training step, ADR 0142).
#[cfg(feature = "devnet")]
pub fn mine_block_with_trainer(
    shared: &Shared,
    keys: &DevnetKeys,
    trainer: Arc<dyn swanomaly_state::train::ModelTrainer>,
    timestamp: u64,
) -> anyhow::Result<Block> {
    let (assembled, payouts, replay) = {
        let mut node = shared.node.lock().map_err(|_| anyhow::anyhow!("node lock poisoned"))?;
        let own = node.chain.trainer();
        node.chain.set_trainer(trainer);
        let built = node.template_and_shares(keys.miner_address(), timestamp);
        node.chain.set_trainer(own);
        let (built, paid) = built.map_err(|e| anyhow::anyhow!("template: {e}"))?;
        node.drop_refused(&built);
        (built, paid, node.chain.replay())
    };
    keys.mine(&assembled, payouts, replay.as_ref())
}

#[cfg(feature = "devnet")]
fn produce(
    shared: &Shared,
    keys: &DevnetKeys,
    _rng: &mut StdRng,
    leave: &[u32],
    timestamp: u64,
) -> anyhow::Result<Option<Accepted>> {
    // The template is built under the node lock; the search runs after it is released, so RPC
    // calls and other tasks are not starved while difficulty makes the search long.
    let (assembled, payouts, replay) = {
        let mut node = shared.node.lock().map_err(|_| anyhow::anyhow!("node lock poisoned"))?;
        // A table left to real miners is detected from the expected fields BEFORE the template is built: building it runs the
        // in-consensus training step (0.5-1.4 s on the heavy tables) under this lock, which would starve the miners' calls.
        let expected = node.chain.expected_next().map_err(|e| anyhow::anyhow!("expected fields: {e}"))?;
        if leave.contains(&expected.table_id) {
            return Ok(None);
        }
        let (built, paid) =
            node.template_and_shares(keys.miner_address(), timestamp).map_err(|e| anyhow::anyhow!("template: {e}"))?;
        node.drop_refused(&built);
        (built, paid, node.chain.replay())
    };
    let block = keys.mine(&assembled, payouts, replay.as_ref())?;
    Ok(Some(shared.accept(block, true)?))
}

/// Release builds: devnet keys never exist, so this is never called.
#[cfg(not(feature = "devnet"))]
fn produce_block_unless(
    _shared: &Shared,
    keys: &DevnetKeys,
    _rng: &mut StdRng,
    _leave: &[u32],
) -> anyhow::Result<Option<Accepted>> {
    keys.unreachable()
}

/// Starts P2P when the node listens or knows a peer: boot nodes from the command line or the
/// network's list, DNS seeds when there are none, and the optional AS map (§6.17).
async fn start_p2p(config: &NodeConfig, chain_id: u32) -> anyhow::Result<Option<swanomaly_p2p::P2pHandle>> {
    use crate::network_defaults::{boot_nodes, dns_seeds, ports, resolve_seeds};
    let net = Network::from_chain_id(chain_id);
    let mut bootnodes = config.bootnodes.clone();
    if bootnodes.is_empty() {
        bootnodes = net.map_or(&[][..], boot_nodes).iter().filter_map(|s| s.parse().ok()).collect();
    }
    let seeds = if bootnodes.is_empty() && !config.p2p_listen.is_empty() {
        let domains = config
            .dns_seeds
            .clone()
            .unwrap_or_else(|| net.map_or_else(Vec::new, |n| dns_seeds(n).iter().map(ToString::to_string).collect()));
        resolve_seeds(&domains, net.map_or(0, |n| ports(n).p2p)).await
    } else {
        Vec::new()
    };
    if config.p2p_listen.is_empty() && bootnodes.is_empty() && seeds.is_empty() {
        return Ok(None);
    }
    let mut p2p_config = P2pConfig::new(chain_id, load_identity(&config.data_dir.join("p2p-identity"))?);
    p2p_config.listen.clone_from(&config.p2p_listen);
    p2p_config.bootnodes = bootnodes;
    p2p_config.seeds = seeds;
    if let Some(path) = &config.asmap {
        let text = std::fs::read_to_string(path).map_err(|e| anyhow::anyhow!("asmap {}: {e}", path.display()))?;
        let map = swanomaly_p2p::asmap::AsMap::parse(&text)?;
        tracing::info!(prefixes = map.len(), "asmap loaded: outbound peers spread across autonomous systems");
        p2p_config.asmap = Some(Arc::new(map));
    }
    let handle = swanomaly_p2p::spawn(p2p_config)?;
    tracing::info!(peer_id = %handle.peer_id, "p2p started");
    Ok(Some(handle))
}

/// Runs the node until Ctrl-C.
#[allow(clippy::too_many_lines, reason = "one listener block per optional service, kept in start-up order")]
pub async fn run(config: NodeConfig) -> anyhow::Result<()> {
    std::fs::create_dir_all(&config.data_dir)?;
    let (chain_id, genesis_hash, start_height) = {
        let node = Node::open(&config.data_dir, config.genesis.as_ref())?;
        (node.chain.chain_id(), node.chain.genesis_hash(), node.chain.height())
    };
    let mut p2p = start_p2p(&config, chain_id).await?;

    // Fast sync (§6.18): headers to the trusted checkpoint, then its snapshot, before the chain
    // opens; the peers connected meanwhile go to normal sync.
    let mut handover = Vec::new();
    if let Some(checkpoint) = config.fast_sync
        && start_height < checkpoint.height
    {
        let handle = p2p.as_mut().ok_or_else(|| anyhow::anyhow!("fast sync needs peers: pass --bootnode or --p2p"))?;
        handover =
            crate::fast_sync::bootstrap(&config.data_dir.join("chain"), genesis_hash, chain_id, checkpoint, handle)
                .await?;
    }

    let mut node = Node::open(&config.data_dir, config.genesis.as_ref())?;
    // Operator recovery (not for a service unit): SWANOMALY_RECOVERY_REWIND=n (1 to 6) disconnects the last n blocks before any
    // work is served. Run it on a copy of the data directory with no peer, to mine a replacement of a stuck tip.
    if let Some(n) = std::env::var("SWANOMALY_RECOVERY_REWIND")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|n| (1..=6).contains(n))
    {
        anyhow::ensure!(
            config.p2p_listen.is_empty() && config.bootnodes.is_empty(),
            "recovery rewind runs with no peer: drop --p2p and --bootnode"
        );
        node.chain.rewind(n)?;
        tracing::warn!(
            blocks = n,
            height = node.chain.height(),
            "RECOVERY: the last blocks were disconnected at startup"
        );
    }
    {
        // ADR 0146: a model on the real-data task needs its file, or every block that draws that table would be invalid.
        let overlay = Overlay::new(node.chain.store());
        let tables = overlay.model_tables().map_err(|e| anyhow::anyhow!("reading the models: {e}"))?;
        let mut versions = Vec::with_capacity(tables.len());
        for id in tables {
            if let Some(m) = overlay.model(id).map_err(|e| anyhow::anyhow!("reading model {id}: {e}"))? {
                versions.push((id, m.task_version));
            }
        }
        let missing = crate::train::real_data_missing(versions);
        anyhow::ensure!(
            missing.is_empty(),
            "the genesis trains tables {missing:?} on real data: start the node with --real-data-dir <dir> (files <table id>.rds, pinned hashes)"
        );
    }
    node.chain.set_reorg_guard(config.reorg_guard);
    // ADR 0167: a build that does not match the registry stops here, with the table and both hashes, and not later by banning honest peers.
    if Network::from_chain_id(chain_id).is_some_and(|n| n != Network::Devnet) {
        node.guard_tables()?;
    }
    node.schedule_time = config.schedule_time;
    let network = Network::from_chain_id(chain_id).map_or("unknown", |n| n.hrp());
    tracing::info!(network, height = node.chain.height(), tip = %hex::encode(node.chain.tip_hash()), "chain opened");
    let shared = Shared::new(node, p2p.as_ref().map(|h| h.commands.clone()))
        .with_storage(config.data_dir.join("snapshots"), config.prune)
        .with_snapshot_interval(config.snapshot_interval);
    let shared = match &config.devnet {
        Some(keys) => shared.with_devnet(Arc::clone(keys)),
        None => shared,
    };

    let admin_token = if config.rpc.is_some() || config.grpc.is_some() {
        Some(load_admin_token(&config.data_dir.join("admin-token"))?)
    } else {
        None
    };
    if let Some(addr) = config.metrics {
        let metrics_shared = shared.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::metrics::serve(metrics_shared, addr).await {
                tracing::error!(error = %e, "metrics server stopped");
            }
        });
    }
    if let Some(addr) = config.grpc {
        let backend: Arc<dyn Backend> = Arc::new(shared.clone());
        let token = admin_token.clone();
        let proxies = config.trusted_proxies.clone();
        tokio::spawn(async move {
            if let Err(e) = swanomaly_rpc::grpc::serve_behind(backend, addr, token, proxies).await {
                tracing::error!(error = %e, "gRPC server stopped");
            }
        });
    }
    if let Some(addr) = config.rpc {
        let mut rpc_config = RpcConfig::new(addr);
        rpc_config.admin_token.clone_from(&admin_token);
        tracing::info!(path = %config.data_dir.join("admin-token").display(), "admin token for admin_* RPC methods");
        let backend: Arc<dyn Backend> = Arc::new(shared.clone());
        tokio::spawn(async move {
            if let Err(e) = swanomaly_rpc::serve(backend, rpc_config).await {
                tracing::error!(error = %e, "JSON-RPC server stopped");
            }
        });
    }

    let keys = config.produce_every.and(config.devnet.clone());
    let interval = config.produce_every.unwrap_or(Duration::from_secs(3_600));
    let mut ticker = tokio::time::interval(interval);
    let mut net = NetState::default();
    if let Some(h) = p2p.as_ref() {
        for peer in handover {
            shared.peers.fetch_add(1, Ordering::Relaxed);
            net.peers.insert(peer);
            let _ = h.commands.send(Command::Request { peer, request: SyncRequest::Status }).await;
        }
    }
    let mut sync_ticker = tokio::time::interval(SYNC_TICK);
    let mut rng = StdRng::from_rng(&mut rand::rng());
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            event = async { match p2p.as_mut() { Some(h) => h.events.recv().await, None => std::future::pending().await } } => {
                let (Some(event), Some(h)) = (event, p2p.as_ref()) else { break };
                #[cfg(test)]
                if hooks::on_event(&config.data_dir, &event) {
                    continue;
                }
                let commands = h.commands.clone();
                on_p2p(&shared, &commands, &mut net, event).await;
            }
            _ = sync_ticker.tick(), if p2p.is_some() => {
                if let Some(h) = p2p.as_ref() {
                    let commands = h.commands.clone();
                    on_sync_tick(&mut net, &commands).await;
                }
            }
            _ = ticker.tick(), if keys.is_some() => {
                if let Some(k) = &keys {
                    match produce_block_unless(&shared, k, &mut rng, &config.leave_to_miners) {
                        Ok(Some(Accepted::Extended { height, hash })) => tracing::info!(height, hash = %hex::encode(hash), "block produced"),
                        Ok(None) => tracing::debug!("drawn table left to real miners"),
                        Ok(Some(other)) => tracing::warn!(?other, "produced block not connected"),
                        Err(e) => tracing::error!(error = %e, "block production failed"),
                    }
                }
            }
        }
    }
    tracing::info!("node stopped");
    Ok(())
}

/// Test hooks of the network loop, keyed by the data directory of a node: lose the block gossip a node receives (a message that never
/// arrived) and count the sync requests a node is asked (what its peers send it).
#[cfg(test)]
pub(crate) mod hooks {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use swanomaly_p2p::{Event, SyncRequest};

    #[derive(Default)]
    struct Hooks {
        deaf_to_blocks: bool,
        served: BTreeMap<&'static str, u64>,
    }

    static HOOKS: Mutex<BTreeMap<PathBuf, Hooks>> = Mutex::new(BTreeMap::new());

    /// While `lost` is true the node in `dir` drops every block it receives by gossip.
    #[cfg_attr(not(feature = "devnet"), allow(dead_code, reason = "used by the devnet-gated tests only"))]
    pub(crate) fn lose_block_gossip(dir: &Path, lost: bool) {
        HOOKS.lock().unwrap().entry(dir.to_path_buf()).or_default().deaf_to_blocks = lost;
    }

    /// How many requests of `kind` (`status`, `headers`, `blocks`, `by_hash`, `snapshot`) the node in `dir` has been asked, or (`lost_block`)
    /// how many gossiped blocks it dropped.
    #[cfg_attr(not(feature = "devnet"), allow(dead_code, reason = "used by the devnet-gated tests only"))]
    pub(crate) fn served(dir: &Path, kind: &str) -> u64 {
        HOOKS.lock().unwrap().get(dir).and_then(|h| h.served.get(kind).copied()).unwrap_or(0)
    }

    /// Called for every network event of the node in `dir`; true: drop the event.
    pub(super) fn on_event(dir: &Path, event: &Event) -> bool {
        let mut all = HOOKS.lock().unwrap();
        let hooks = all.entry(dir.to_path_buf()).or_default();
        if let Event::Request { request, .. } = event {
            let kind = match request {
                SyncRequest::Status => "status",
                SyncRequest::Headers { .. } => "headers",
                SyncRequest::Blocks { .. } => "blocks",
                SyncRequest::BlocksByHash { .. } => "by_hash",
                SyncRequest::SnapshotList | SyncRequest::SnapshotChunk { .. } => "snapshot",
            };
            *hooks.served.entry(kind).or_default() += 1;
        }
        let lost = hooks.deaf_to_blocks && matches!(event, Event::Block { .. });
        if lost {
            *hooks.served.entry("lost_block").or_default() += 1;
        }
        lost
    }
}

#[cfg(test)]
mod admin_token_tests {
    use super::*;

    #[test]
    fn a_new_token_is_64_hex_characters_kept_in_the_file_and_reused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("admin-token");
        let token = load_admin_token(&path).unwrap();
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), token);
        assert_eq!(load_admin_token(&path).unwrap(), token, "the same token at the next start");
        assert!(!dir.path().join("admin-token.new").exists(), "no temporary file is left");
    }

    /// Review 2026-12-19, L-7: an empty file (a `touch`, a crash between creating and filling it) used to become the token, and an empty
    /// token matches a `Bearer ` header with nothing after it.
    #[test]
    fn an_empty_or_short_token_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("admin-token");
        for bad in ["", "\n", "   ", "short"] {
            std::fs::write(&path, bad).unwrap();
            let token = load_admin_token(&path).unwrap();
            assert!(token.len() >= MIN_ADMIN_TOKEN_LEN, "{bad:?} was kept");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), token);
        }
    }

    #[test]
    fn an_operator_token_of_enough_length_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("admin-token");
        let mine = "operator-chosen-token-0123456789abcdef";
        std::fs::write(&path, format!("{mine}\n")).unwrap();
        assert_eq!(load_admin_token(&path).unwrap(), mine);
    }

    /// Review 2026-12-19, L-7: the file is private from its creation, not after a write at the umask's permissions.
    #[cfg(unix)]
    #[test]
    fn the_token_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("admin-token");
        load_admin_token(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        // A file made wider by an operator or an older version is narrowed at the next start.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        load_admin_token(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_created_with_mode_0600_whatever_the_umask() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret");
        write_private(&path, b"x").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

/// Tests of the sync state machine that need no chain (review 2026-12-19, node network zone).
#[cfg(test)]
mod sync_state_tests {
    use super::*;

    /// A peer that shows a header nobody can serve (a hash that does not exist, with a ticket that wins its own target) used to leave the hash in
    /// the queue for ever: the node was never idle again, so the stale-sync reset and the status requests that start a sync were both off until
    /// a restart (H3 of the review).
    #[tokio::test]
    async fn a_queued_hash_that_nobody_serves_does_not_stop_the_sync_for_good() {
        let (commands, _kept) = mpsc::channel(64);
        let mut net = NetState::default();
        let liar = swanomaly_p2p::PeerId::random();
        net.peers.insert(liar);
        net.sync_peer = Some(liar);
        net.queue.push_back((5, Hash::default()));
        net.sync_since = Instant::now().checked_sub(SYNC_STALE + Duration::from_secs(5));
        assert!(net.sync_since.is_some(), "the clock of this machine is too young for the test");
        on_sync_tick(&mut net, &commands).await;
        assert!(net.sync_peer.is_none(), "the stale sync must be dropped even though a hash is still queued");
        assert!(net.queue.is_empty() && net.requested.is_empty(), "and the hash that nobody serves with it");
    }
}
