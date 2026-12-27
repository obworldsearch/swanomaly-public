//! The running node: chain, mempool, JSON-RPC, P2P sync and gossip, and the devnet producer.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use borsh::BorshDeserialize;
use rand::SeedableRng;
use rand::rngs::StdRng;
use ruint::aliases::U256;
use tokio::sync::{broadcast, mpsc, watch};

use swanomaly_mempool::{Mempool, MempoolConfig, StoreView};
use swanomaly_p2p::{
    Command, Event, Keypair, MessageId, Multiaddr, P2pConfig, PeerId, Reach, SYNC_MAX_BLOCKS, SYNC_MAX_BYTES,
    SYNC_MAX_HEADERS, SyncRequest, SyncResponse,
};
use swanomaly_primitives::block::{Block, BlockHeader, ShareLeaf};
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::params::{MAX_BLOCK_SIZE, PRUNED_BODIES, SNAPSHOT_INTERVAL};
use swanomaly_primitives::state::{HeldoutRecord, ModelRecord, TableState};
use swanomaly_primitives::transaction::SignedTransaction;
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::{
    AccountInfo, Backend, BlockId, DifficultyInfo, DrawInfo, NetworkInfo, RpcConfig, RpcError, TemplateInfo, TipEvent,
};
use swanomaly_state::genesis::Genesis;
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};
use swanomaly_state::transition::{RoundParams, TemplateRequest, check_share};
use swanomaly_state::{BlockError, Overlay, StateKey};

use crate::behind::{Claim, Claims, Hold, Progress, hold};
use crate::chain::{Accepted, Chain, ChainError};
use crate::db::ChainDb;
use crate::devnet::DevnetKeys;
use crate::share_gate::{Offered, ShareGate, Turned, source_of};

/// Node clock in Unix seconds. Used only by the future-time rule and for templates.
#[must_use]
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Most shares kept per round: well above the 128 that are paid, so a flood cannot grow the pool without bound. Once full, the
/// lowest tickets stay, so that a miner who comes late in a long round keeps the same chance as the first ones.
const SHARE_POOL_ROUND_CAP: usize = 1_024;

/// How long a share handed over by RPC waits for a replay place before it is turned away.
const SHARE_WAIT: Duration = Duration::from_secs(2);

/// Whether the share was refused by its replay, the only refusal that counts against a source. What is refused before costs next to
/// nothing and counts against nobody (an honest share can be late), and so does a replay that this node could not run.
fn is_bad_share(error: &BlockError) -> bool {
    matches!(error, BlockError::Shares("share does not replay to its trace or misses the rarity threshold"))
}

/// What the cheap checks of a share found: nothing to replay, or what its replay needs.
enum Precheck {
    Settled(ShareStatus),
    Replay(ReplayJob),
}

/// Taken under the node lock for a replay that runs outside it.
struct ReplayJob {
    round: RoundParams,
    replay: Arc<dyn AttemptReplay>,
    chain_id: u32,
}

/// Stands for the simulator while the cheap checks of a share run: it only notes that they were all passed.
#[derive(Default)]
struct NotYet(AtomicBool);

impl AttemptReplay for NotYet {
    fn replay(&self, _table: u32, _version: u32, _seed: &Hash, _rarity: i64) -> Result<Replayed, ReplayError> {
        self.0.store(true, Ordering::Relaxed);
        Err(ReplayError::NoEngine)
    }
}

/// A share from the network waiting for the worker.
pub(crate) struct NetworkShare {
    commands: mpsc::Sender<Command>,
    id: MessageId,
    from: PeerId,
    leaf: ShareLeaf,
}

/// What the node did with a share handed to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareStatus {
    /// Replayed, new, and kept for the round it belongs to.
    Kept {
        /// The next block can list this share, so the templates change.
        next_template: bool,
    },
    /// Already known.
    Duplicate,
    /// The round it belongs to is no longer (or not yet) near the tip.
    Stale,
    /// The round is the right one but its pool holds [`SHARE_POOL_ROUND_CAP`] shares that all rank before this one: it is not kept
    /// (W7). Not an error of the miner: this share could not have been paid by this node.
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
const TEMPLATE_CACHE_CAP: usize = 2048;
/// Most transaction and share bytes kept in the template cache: each entry carries its own copy of what its block holds.
const TEMPLATE_CACHE_BYTES: usize = 128 * 1024 * 1024;

/// Which of the cached entries, given as (age rank, bytes), to drop so that one more of `add` bytes fits: the oldest first.
fn oldest_to_drop<K: Ord + Copy, A: Ord + Copy>(
    entries: &[(K, A, usize)],
    add: usize,
    max_entries: usize,
    max_bytes: usize,
) -> Vec<K> {
    let (mut count, mut bytes) = (entries.len(), entries.iter().map(|(_, _, b)| *b).sum::<usize>());
    let mut drop = Vec::new();
    if count < max_entries && bytes.saturating_add(add) <= max_bytes {
        return drop;
    }
    let mut by_age: Vec<_> = entries.to_vec();
    by_age.sort_by_key(|(_, at, _)| *at);
    for (key, _, size) in by_age {
        if count < max_entries && bytes.saturating_add(add) <= max_bytes {
            break;
        }
        drop.push(key);
        count -= 1;
        bytes -= size;
    }
    drop
}

/// Templates the node builds (a template served from the cache costs nothing). A build holds the node lock and the miner address is free to
/// choose, so builds draw on a budget (review 2026-12-19, H4). The budget counts the time a build held the lock: it costs as many units as
/// `TEMPLATE_LOCK_SHARE` times that time needs, at least one, and a unit is earned every `TEMPLATE_BUILD_EVERY`. So builds hold the lock at
/// most a quarter of the time however slow they are, and cheap ones (the training step and the share replays are remembered after the first
/// build on a tip) are counted as cheap: a public node serves the miners that have no node of their own. A miner that already has work on
/// the tip is rebuilt only from what is above half the saved budget, so that refreshes never use up what a new tip needs. The saved budget
/// is 20 s of earning, so that slow builds too are there for a new tip.
const TEMPLATE_BUILD_BURST: u32 = 10_000;
const TEMPLATE_BUILD_EVERY: Duration = Duration::from_millis(2);
const TEMPLATE_LOCK_SHARE: u32 = 4;
/// A miner whose share the node kept within this many blocks has done work: its builds draw on a second budget of the same size first, which
/// a caller with addresses that never did any cannot spend.
const SHARER_BLOCKS: u64 = 30;
/// Most such miners remembered.
const SHARERS_CAP: usize = 4096;

/// The budget of template builds, kept as time: one build costs `every` of it and at most `burst` builds are saved up. Nothing is rounded,
/// so the budget fills at the same rate however often it is asked.
#[derive(Debug)]
struct TemplateBudget {
    credit: Duration,
    at: Instant,
    burst: u32,
    every: Duration,
}

impl TemplateBudget {
    fn new(burst: u32, every: Duration, now: Instant) -> TemplateBudget {
        TemplateBudget { credit: every.saturating_mul(burst), at: now, burst, every }
    }

    fn fill(&mut self, now: Instant) {
        let full = self.every.saturating_mul(self.burst);
        self.credit = self.credit.saturating_add(now.saturating_duration_since(self.at)).min(full);
        // The clock of the budget never goes back, or the same time would be credited twice.
        self.at = self.at.max(now);
    }

    /// Whether a build can be taken at `now`.
    fn ready(&mut self, now: Instant) -> bool {
        self.fill(now);
        self.credit >= self.every
    }

    /// Whether more than half of the burst is saved.
    fn spare(&mut self, now: Instant) -> bool {
        self.fill(now);
        self.credit > self.every.saturating_mul(self.burst / 2)
    }

    fn is_full(&mut self, now: Instant) -> bool {
        self.fill(now);
        self.credit >= self.every.saturating_mul(self.burst)
    }

    /// Takes what a build cost beyond the unit already taken. What is not saved is owed: the clock of the budget moves ahead by it, so
    /// nothing is earned until it is paid. Without that, a build longer than the saved credit would cost no more than that credit.
    fn charge(&mut self, units: u32) {
        let cost = self.every.saturating_mul(units);
        if let Some(rest) = self.credit.checked_sub(cost) {
            self.credit = rest;
        } else {
            self.at = self.at.checked_add(cost.saturating_sub(self.credit)).unwrap_or(self.at);
            self.credit = Duration::ZERO;
        }
    }

    /// Takes one build at `now`; false when the budget is spent.
    fn take(&mut self, now: Instant) -> bool {
        self.fill(now);
        let Some(rest) = self.credit.checked_sub(self.every) else { return false };
        self.credit = rest;
        true
    }
}

/// One client's own part of those builds: a burst, then one every two seconds. Beyond its part a client may still build while the node holds more
/// than half its burst, so that a client alone (a pool, when blocks come fast) is not held back; the other half is reached only through a
/// client's own part, so that one address cannot take the builds of everybody else. The part is small on purpose: a saved part is used up
/// only as fast as the node serves it, so with a large one a few dozen addresses live on theirs for minutes and take every build (measured
/// with 250 saved and 40 addresses: new miners had work 3.5 % of the time). The node earns a thousand times what one address does: up to
/// some 500 addresses their saved parts are gone within a minute, and nearer a thousand they last for minutes; beyond a thousand their
/// refills alone are more than the node earns.
const CLIENT_BUILD_BURST: u32 = 20;
const CLIENT_BUILD_EVERY: Duration = Duration::from_secs(2);
/// Most clients whose part is kept.
const CLIENT_BUDGETS_CAP: usize = 4096;

/// What a caller is counted as, the group the request limiter and the connection cap use (an IPv4 address, the /64 of an IPv6 one). `None`
/// for a caller on this machine, which has no part of its own.
fn build_client(ip: IpAddr) -> Option<IpAddr> {
    (!ip.to_canonical().is_loopback()).then(|| swanomaly_rpc::connections::client_group(ip))
}

/// The builds the node may still make, the part of each client in them, and the builds kept for miners that have done work.
#[derive(Debug)]
struct TemplateBudgets {
    node: TemplateBudget,
    sharers: TemplateBudget,
    /// Burst and refill of one client's part.
    part: (u32, Duration),
    clients: BTreeMap<IpAddr, TemplateBudget>,
}

/// The budget a build drew on, to charge it what it cost once it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawn {
    Sharers,
    Common,
    Refresh,
}

impl TemplateBudgets {
    fn new(node: TemplateBudget, part: (u32, Duration)) -> TemplateBudgets {
        let sharers = TemplateBudget::new(node.burst, node.every, node.at);
        TemplateBudgets { node, sharers, part, clients: BTreeMap::new() }
    }

    /// Takes one build; `sharer` when the miner of the template is one whose share the node kept lately, `holds_work` when it has a
    /// template on this tip already (a refresh, which waits when the saved budget is half spent).
    fn draw(&mut self, client: Option<IpAddr>, sharer: bool, holds_work: bool, now: Instant) -> Option<Drawn> {
        if sharer && (!holds_work || self.sharers.spare(now)) && self.sharers.take(now) {
            return Some(Drawn::Sharers);
        }
        if holds_work {
            // A refresh is paid from what the node can spare and never from the client's part, which is kept for the miners of that
            // address that have no work yet.
            return (self.node.spare(now) && self.node.take(now)).then_some(Drawn::Refresh);
        }
        self.take(client, now).then_some(Drawn::Common)
    }

    /// Charges a finished build the time it held the node lock.
    fn charge(&mut self, drawn: Drawn, client: Option<IpAddr>, held: Duration) {
        let units =
            held.as_nanos().saturating_mul(u128::from(TEMPLATE_LOCK_SHARE)).div_ceil(self.node.every.as_nanos().max(1));
        let extra = u32::try_from(units.saturating_sub(1)).unwrap_or(u32::MAX);
        match drawn {
            Drawn::Sharers => self.sharers.charge(extra),
            Drawn::Refresh => self.node.charge(extra),
            Drawn::Common => {
                self.node.charge(extra);
                if let Some(part) = client.and_then(build_client).and_then(|k| self.clients.get_mut(&k)) {
                    part.charge(extra);
                }
            }
        }
    }

    /// Takes one build for `client` at `now`. A client over its part takes only what the node can spare, and a build the node refuses
    /// costs the client nothing.
    fn take(&mut self, client: Option<IpAddr>, now: Instant) -> bool {
        let Some(key) = client.and_then(build_client) else { return self.node.take(now) };
        if self.clients.len() >= CLIENT_BUDGETS_CAP && !self.clients.contains_key(&key) {
            // A full part costs nothing to meet again.
            self.clients.retain(|_, b| !b.is_full(now));
            if self.clients.len() >= CLIENT_BUDGETS_CAP {
                self.clients.clear();
            }
        }
        let (burst, every) = self.part;
        let part = self.clients.entry(key).or_insert_with(|| TemplateBudget::new(burst, every, now));
        let own = part.ready(now);
        if !(own || self.node.spare(now)) || !self.node.take(now) {
            return false;
        }
        // A spare build costs the client nothing of its part: it has none saved.
        if own {
            part.take(now);
        }
        true
    }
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

/// One unit of a peer's budget in billionths: one nanosecond at `r` units a second is `r` billionths, so no interval is rounded away.
const PEER_UNIT: u64 = 1_000_000_000;

#[derive(Debug)]
struct PeerBudget {
    nano: u64,
    at: Instant,
    refused: u32,
}

impl PeerBudgets {
    /// Charges `cost` to `peer` at `now`. The status request is always served (it costs next to nothing and a peer needs it to know us); a
    /// request above the budget is refused, and a peer refused `PEER_REFUSALS_BAN` times with no request served in between is banned.
    pub(crate) fn admit(&mut self, peer: swanomaly_p2p::PeerId, cost: u64, now: Instant) -> Admission {
        if self.peers.len() >= PEER_BUDGETS_CAP && !self.peers.contains_key(&peer) {
            // Forget the peers that are back to a full budget: they cost nothing to meet again.
            self.peers.retain(|_, b| b.nano < PEER_BURST * PEER_UNIT);
        }
        let b = self.peers.entry(peer).or_insert(PeerBudget { nano: PEER_BURST * PEER_UNIT, at: now, refused: 0 });
        let elapsed_ns = u64::try_from(now.saturating_duration_since(b.at).as_nanos()).unwrap_or(u64::MAX);
        b.nano = b.nano.saturating_add(elapsed_ns.saturating_mul(PEER_REFILL)).min(PEER_BURST * PEER_UNIT);
        b.at = b.at.max(now);
        if cost <= 1 {
            return Admission::Serve;
        }
        if b.nano >= cost.saturating_mul(PEER_UNIT) {
            b.nano -= cost * PEER_UNIT;
            b.refused = 0;
            Admission::Serve
        } else {
            b.refused += 1;
            if b.refused >= PEER_REFUSALS_BAN { Admission::Ban } else { Admission::Refuse }
        }
    }
}

/// Size of a sync answer as counted against the upload ceiling.
fn answer_bytes(response: &SyncResponse) -> u64 {
    let total = |parts: &[Vec<u8>]| parts.iter().map(|p| p.len() as u64).sum();
    match response {
        SyncResponse::Blocks(parts) | SyncResponse::Headers(parts) => total(parts),
        SyncResponse::Chunk { data, .. } => data.len() as u64,
        SyncResponse::Snapshots(offers) => 128 * offers.len() as u64,
        SyncResponse::Status { .. } => 128,
    }
}

/// What a node gives away to its peers in sync answers, held to a number of megabytes an hour. Gossip is not counted: it is
/// bounded by the number of connections. A quarter of an hour of the ceiling may be spent at once, and one answer may
/// overdraw it: nothing more is served until the debt is repaid.
#[derive(Debug)]
pub(crate) struct UploadBudget {
    per_hour: u64,
    /// Bytes that may still be served; negative after a large answer.
    left: i64,
    at: Instant,
}

impl UploadBudget {
    pub(crate) fn new(mb_per_hour: u32, now: Instant) -> UploadBudget {
        let per_hour = u64::from(mb_per_hour) * 1_000_000;
        UploadBudget { per_hour, left: i64::try_from(per_hour / 4).unwrap_or(i64::MAX), at: now }
    }

    /// Whether something may be served now.
    pub(crate) fn open(&mut self, now: Instant) -> bool {
        let elapsed_ms = now.saturating_duration_since(self.at).as_millis();
        let earned = elapsed_ms * u128::from(self.per_hour) / 3_600_000;
        if earned > 0 {
            self.at = now;
            let cap = i64::try_from(self.per_hour / 4).unwrap_or(i64::MAX);
            self.left = self.left.saturating_add(i64::try_from(earned).unwrap_or(i64::MAX)).min(cap);
        }
        self.left > 0
    }

    pub(crate) fn charge(&mut self, bytes: u64) {
        self.left = self.left.saturating_sub(i64::try_from(bytes).unwrap_or(i64::MAX));
    }
}

/// The empty answer to a request that is refused.
fn empty_answer(request: &SyncRequest) -> Option<SyncResponse> {
    Some(match request {
        SyncRequest::Status => return None,
        SyncRequest::Headers { .. } => SyncResponse::Headers(Vec::new()),
        SyncRequest::Blocks { .. } | SyncRequest::BlocksByHash { .. } => SyncResponse::Blocks(Vec::new()),
        SyncRequest::SnapshotList => SyncResponse::Snapshots(Vec::new()),
        SyncRequest::SnapshotChunk { height, index } => {
            SyncResponse::Chunk { height: *height, index: *index, data: Vec::new() }
        }
    })
}

/// A template handed to a miner, with what it was built on.
struct CachedTemplate {
    at: Instant,
    tip: Hash,
    paid_pool: usize,
    info: TemplateInfo,
    /// Encoded size of its transactions and paid shares.
    bytes: usize,
}

#[derive(Default)]
struct SharePool {
    rounds: BTreeMap<(u64, Hash), Vec<ShareLeaf>>,
    seen: BTreeSet<Hash>,
    /// Miners whose share was kept, with the height of its round (see `SHARER_BLOCKS`).
    sharers: BTreeMap<Address, u64>,
}

impl SharePool {
    /// Keeps the open round (above `tip_height`); the shares of a closed round can no longer be paid (ADR 0177).
    fn prune(&mut self, tip_height: u64) {
        self.rounds.retain(|(height, _), _| *height > tip_height);
        self.sharers.retain(|_, height| height.saturating_add(SHARER_BLOCKS) >= tip_height);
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

    /// The shares a block of `timestamp` on the tip pays: those of its own round (ADR 0177), sorted and capped (§6.12).
    fn current_shares(&self, timestamp: u64) -> Result<Vec<ShareLeaf>, BlockError> {
        let tip = self.chain.tip();
        let tip_hash = self.chain.tip_hash();
        let mut pooled = self.shares.rounds.get(&(tip.height + 1, tip_hash)).cloned().unwrap_or_default();
        // After a stall the shares of one round can carry different difficulties (ADR 0151); only those of the difficulty of this block
        // are paid, so the block carries a list every node accepts.
        let expected = self.chain.expected_next_at(timestamp)?;
        pooled.retain(|s| {
            s.template.difficulty_bits == expected.difficulty_bits && s.template.rarity_bits == expected.rarity_bits
        });
        Ok(swanomaly_consensus::rules::select_paid_shares(pooled))
    }

    /// Shares pooled for the open round (what the next template pays, before the selection).
    fn open_round_pool(&self) -> usize {
        let key = (self.chain.tip().height + 1, self.chain.tip_hash());
        self.shares.rounds.get(&key).map_or(0, Vec::len)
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
        if key == (tip.height + 1, self.chain.tip_hash()) {
            let expected = self.chain.expected_next_at(leaf.template.timestamp)?;
            Ok(RoundParams::open(tip.height + 1, self.chain.tip_hash(), &expected))
        } else {
            Err(BlockError::Shares("not a round near the tip"))
        }
    }

    /// The answer to a share that needs no replay, if it is one.
    fn share_settled(&self, round: &RoundParams, leaf: &ShareLeaf) -> Option<ShareStatus> {
        if leaf.commitment().is_ok_and(|c| self.shares.seen.contains(&c)) {
            return Some(ShareStatus::Duplicate);
        }
        // The ticket is only claimed here; a share that ranks low enough to be kept is replayed before it is believed.
        let full_and_worse = self.shares.rounds.get(&(round.height, round.prev_hash)).is_some_and(|pool| {
            pool.len() >= SHARE_POOL_ROUND_CAP && pool.iter().all(|kept| kept.sort_key() <= leaf.sort_key())
        });
        full_and_worse.then_some(ShareStatus::RoundFull)
    }

    /// Keeps a share that was replayed against `round`, unless the tip moved on meanwhile.
    pub(crate) fn keep_share(&mut self, round: &RoundParams, leaf: ShareLeaf) -> ShareStatus {
        let open = (round.height, round.prev_hash) == (self.chain.tip().height + 1, self.chain.tip_hash());
        let Ok(commitment) = leaf.commitment() else { return ShareStatus::Stale };
        if !open {
            return ShareStatus::Stale;
        }
        if !self.shares.seen.insert(commitment) {
            return ShareStatus::Duplicate;
        }
        let pool = self.shares.rounds.entry((round.height, round.prev_hash)).or_default();
        let miner = leaf.template.miner;
        if pool.len() >= SHARE_POOL_ROUND_CAP {
            // Full: the highest ticket leaves if this one is lower. The one that leaves stays in `seen`, so it is not replayed again.
            match pool.iter_mut().max_by_key(|kept| kept.sort_key()) {
                Some(worst) if leaf.sort_key() < worst.sort_key() => *worst = leaf,
                _ => {
                    self.shares.seen.remove(&commitment);
                    return ShareStatus::RoundFull;
                }
            }
        } else {
            pool.push(leaf);
        }
        if self.shares.sharers.len() < SHARERS_CAP || self.shares.sharers.contains_key(&miner) {
            self.shares.sharers.insert(miner, round.height);
        }
        ShareStatus::Kept { next_template: open }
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

    /// Drops from the pool the transactions refused while `assembled` was built from the current pool (for example a sponsorship over a
    /// cap), with the same sender's later nonces. Left in, they keep their nonce, so that a sender who sends the same nonce again is
    /// answered "replacement fee too low", and they take template room from payments. A transaction refused for its balance or its nonce
    /// stays: that can change with the next block. Call it with the lock that built the template still held. Returns how many were dropped.
    pub fn drop_refused(&mut self, assembled: &swanomaly_state::transition::Assembled) -> usize {
        if assembled.executed.rejected.is_empty() {
            return 0;
        }
        let candidates = self.mempool.select(&self.view(), MAX_BLOCK_SIZE);
        let ids: Vec<Hash> = assembled
            .executed
            .rejected
            .iter()
            .filter(|(_, e)| {
                use swanomaly_state::TxError;
                !matches!(e, TxError::BadNonce | TxError::InsufficientFunds | TxError::Overflow | TxError::State(_))
            })
            .filter_map(|(i, _)| candidates.get(*i).and_then(|t| t.tx.id().ok()))
            .collect();
        let mut dropped = 0;
        for id in ids {
            dropped += self.mempool.drop_with_descendants(&id).len();
        }
        if dropped > 0 {
            tracing::info!(dropped, "transactions refused by block assembly were dropped from the pool");
        }
        dropped
    }

    /// A template on the tip, paying the shares of its own round; the block must carry the same list.
    pub fn template_and_shares(
        &self,
        miner: Address,
        clock: u64,
    ) -> Result<(swanomaly_state::transition::Assembled, Vec<ShareLeaf>), BlockError> {
        let clock = if self.schedule_time {
            let tip = self.chain.tip_hash();
            self.chain.header(&tip).map_or(clock, |h| h.timestamp + swanomaly_primitives::params::TARGET_BLOCK_TIME)
        } else {
            clock
        };
        let timestamp = clock.max(self.chain.next_min_timestamp());
        let shares = self.current_shares(timestamp)?;
        let req = TemplateRequest {
            miner,
            timestamp,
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
    build_budget: Arc<Mutex<TemplateBudgets>>,
    /// What the connected peers claim and have shown, kept by the network loop for the work guard (see `behind`).
    claims: Arc<Mutex<Claims>>,
    /// End of the start-up hold, until it is over.
    start_until: Arc<Mutex<Option<Instant>>>,
    /// Bounds what checking shares can take (see `share_gate`).
    share_gate: Arc<ShareGate<NetworkShare>>,
    /// Operator override: hand out work even while clearly behind.
    mine_while_behind: bool,
    peer_required: bool,
    /// When a refusal of work was last logged.
    refusal_logged: Arc<Mutex<Option<Instant>>>,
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
            // A third of the cores for the shares handed over by RPC, and one worker for those of the network: the rest is for blocks,
            // templates, transactions and calls.
            share_gate: ShareGate::new(std::thread::available_parallelism().map_or(2, |n| n.get() / 3)),
            templates: Arc::new(Mutex::new(BTreeMap::new())),
            claims: Arc::new(Mutex::new(Claims::default())),
            start_until: Arc::new(Mutex::new(None)),
            mine_while_behind: false,
            peer_required: false,
            refusal_logged: Arc::new(Mutex::new(None)),
            build_budget: Arc::new(Mutex::new(TemplateBudgets::new(
                TemplateBudget::new(TEMPLATE_BUILD_BURST, TEMPLATE_BUILD_EVERY, Instant::now()),
                (CLIENT_BUILD_BURST, CLIENT_BUILD_EVERY),
            ))),
        }
    }

    /// Hands out mining work even while the peers show that the node is catching up (the operator's override).
    #[must_use]
    pub fn with_mine_while_behind(mut self, on: bool) -> Shared {
        self.mine_while_behind = on;
        self
    }

    /// Holds mining work for at most `limit` while the first peers report (only for a node that has peers to dial).
    #[must_use]
    pub fn with_startup_hold(self, limit: Duration) -> Shared {
        if let Ok(mut until) = self.start_until.lock() {
            *until = Some(Instant::now() + limit);
        }
        self
    }

    /// Holds mining work whenever no peer has reported, however long the node has been up.
    #[must_use]
    pub fn with_peer_required(mut self) -> Shared {
        self.peer_required = true;
        self
    }

    /// Records what the peers claim and have shown.
    fn note_claims(&self, net: &NetState) {
        if let Ok(mut claims) = self.claims.lock() {
            *claims = net.claims();
        }
    }

    /// Why no work would be handed out for this tip now, if so.
    fn held(&self, height: u64, work: U256) -> Option<Hold> {
        if self.mine_while_behind {
            return None;
        }
        self.claims.lock().ok().and_then(|claims| {
            if self.peer_required && !claims.heard {
                return Some(Hold::NoPeer);
            }
            let mut until = self.start_until.lock().ok()?;
            hold(&claims, &mut until, height, work, Instant::now())
        })
    }

    /// Refuses mining work while the node is catching up (see `behind`).
    fn check_in_step(&self, height: u64, work: U256) -> Result<(), RpcError> {
        let Some(held) = self.held(height, work) else { return Ok(()) };
        let why = match held {
            Hold::NoPeer => format!("the node has no peer yet (height {height}): a block mined alone would be lost"),
            Hold::Starting => format!(
                "the node has just started and waits for its peers (height {height}, at most {} s)",
                crate::behind::STARTUP_HOLD.as_secs()
            ),
            Hold::CatchingUp(theirs) => {
                format!("the node is catching up (height {height}, its peers are at {theirs})")
            }
        };
        if let Ok(mut last) = self.refusal_logged.lock()
            && last.is_none_or(|at| at.elapsed() >= Duration::from_secs(60))
        {
            *last = Some(Instant::now());
            tracing::warn!(reason = %why, "no mining work is handed out (override: --mine-while-behind)");
        }
        Err(RpcError {
            code: swanomaly_rpc::codes::NOT_SYNCED,
            message: format!("{why}: no work until it is in step; the operator can override with --mine-while-behind"),
        })
    }

    /// Takes one template build; `None` when the budget, or the part of `client` in it, is spent.
    fn draw_template_build(&self, client: Option<IpAddr>, sharer: bool, holds_work: bool) -> Option<Drawn> {
        let Ok(mut budget) = self.build_budget.lock() else { return None };
        budget.draw(client, sharer, holds_work, Instant::now())
    }

    /// Sets the number of replay places and the length of the slowing of a source (tests that must not depend on the machine).
    #[cfg(all(test, feature = "devnet"))]
    pub(crate) fn set_share_gate(&mut self, places: usize, ban: Duration) {
        self.share_gate = ShareGate::with_ban(places, ban);
    }

    /// Sets the budget of template builds: a burst, then one more every `every` (tests that build many templates in a row).
    #[cfg(all(test, feature = "devnet"))]
    pub(crate) fn set_template_budget(&self, burst: u32, every: Duration) {
        if let Ok(mut b) = self.build_budget.lock() {
            let now = Instant::now();
            b.node = TemplateBudget::new(burst, every.max(Duration::from_nanos(1)), now);
            b.sharers = TemplateBudget::new(burst, every.max(Duration::from_nanos(1)), now);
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
        match self.precheck_share(&leaf)? {
            Precheck::Settled(status) => Ok(status),
            Precheck::Replay(job) => self.replay_share(&job, leaf, gossip),
        }
    }

    /// Everything that can be said of a share without its replay: its round, whether it is already kept or its round full, its
    /// template and its ticket (the checks of `check_share` itself, run up to the simulator).
    fn precheck_share(&self, leaf: &ShareLeaf) -> Result<Precheck, BlockError> {
        let asked = Instant::now();
        let job = {
            let node = self.node.lock().map_err(|_| BlockError::Shares("node lock poisoned"))?;
            if asked.elapsed() > SLOW_OP {
                tracing::warn!(waited_ms = millis(asked.elapsed()), "a share waited for the node lock");
            }
            // A share found before the genesis time must not be kept for block 1 either.
            if !node.chain.has_started(now()) {
                return Err(BlockError::Shares("the chain has not started yet"));
            }
            let round = node.round_of_share(leaf)?;
            if let Some(status) = node.share_settled(&round, leaf) {
                return Ok(Precheck::Settled(status));
            }
            ReplayJob { round, replay: node.chain.replay(), chain_id: node.chain.chain_id() }
        };
        let reached = NotYet::default();
        if let Err(e) = check_share(job.chain_id, &job.round, leaf, &reached)
            && !reached.0.load(Ordering::Relaxed)
        {
            return Err(e);
        }
        Ok(Precheck::Replay(job))
    }

    /// The replay of a share that passed [`Self::precheck_share`], and what follows.
    fn replay_share(&self, job: &ReplayJob, leaf: ShareLeaf, gossip: bool) -> Result<ShareStatus, BlockError> {
        let replayed = Instant::now();
        let checked = check_share(job.chain_id, &job.round, &leaf, job.replay.as_ref());
        if replayed.elapsed() > SLOW_OP {
            tracing::warn!(replay_ms = millis(replayed.elapsed()), "slow share replay");
        }
        checked?;
        let bytes = encode(&leaf)?;
        let status =
            self.node.lock().map_err(|_| BlockError::Shares("node lock poisoned"))?.keep_share(&job.round, leaf);
        if let ShareStatus::Kept { next_template } = status {
            if gossip {
                self.publish(Command::PublishShare(bytes));
            }
            if next_template {
                // The next template pays one more share.
                let _ = self.work_updates.send(());
            }
        }
        Ok(status)
    }

    /// Counts what became of a share of `source`: one its replay refused counts against it, a kept one forgives.
    fn count_share(&self, source: Option<IpAddr>, outcome: &Result<ShareStatus, BlockError>) {
        match outcome {
            Ok(ShareStatus::Kept { .. }) => self.share_gate.forgive(source),
            Err(e) if is_bad_share(e) => self.share_gate.strike(source, Instant::now()),
            _ => {}
        }
    }

    /// The RPC answer to a share the gate turned away.
    fn turned_away(&self, why: Turned) -> RpcError {
        self.metrics.share_turned_away(why);
        let message = match why {
            Turned::Banned => "too many refused shares from this address: try again later",
            Turned::Busy => "the node is busy checking shares",
        };
        RpcError { code: swanomaly_rpc::codes::RATE_LIMITED, message: message.into() }
    }

    /// A share from the network: queued for the worker, so that shares never hold up blocks and transactions. One that is left aside
    /// (slowed source, full queue) is neither relayed nor held against its sender.
    fn queue_network_share(
        &self,
        commands: &mpsc::Sender<Command>,
        id: MessageId,
        from: PeerId,
        source: Option<IpAddr>,
        leaf: ShareLeaf,
    ) {
        let share = NetworkShare { commands: commands.clone(), id, from, leaf };
        let left = match self.share_gate.offer(source, share) {
            Offered::Queued { start_worker, pushed_out } => {
                if start_worker {
                    tokio::spawn(self.clone().check_network_shares());
                }
                pushed_out
            }
            Offered::Left(share) => Some(share),
        };
        if let Some(share) = left {
            self.metrics.share_left_aside();
            let _ = commands.try_send(Command::Ignore { id: share.id, from: share.from });
        }
    }

    /// The network worker: one replay at a time, until the queue is empty. A share is relayed only once verified and kept.
    async fn check_network_shares(self) {
        while let Some((source, share)) = self.share_gate.next_offered() {
            let NetworkShare { commands, id, from, leaf } = share;
            let outcome = if self.share_gate.banned(source) {
                None
            } else {
                let node = self.clone();
                tokio::task::spawn_blocking(move || {
                    let outcome = node.take_share_with(leaf, false);
                    node.count_share(source, &outcome);
                    outcome
                })
                .await
                .ok()
            };
            let command = match outcome {
                // A share is useful to others only if it was new to us; an old or early one is neither relayed nor punished.
                Some(Ok(ShareStatus::Kept { .. })) => Command::Validate { id, from, accept: true },
                None
                | Some(
                    Ok(ShareStatus::Duplicate | ShareStatus::Stale | ShareStatus::RoundFull)
                    | Err(BlockError::Shares("not a round near the tip")),
                ) => Command::Ignore { id, from },
                Some(Err(_)) => Command::Validate { id, from, accept: false },
            };
            let _ = commands.send(command).await;
        }
    }

    /// The last template built for `miner` on this tip, however old: still good work when a new one cannot be built.
    fn last_template(&self, miner: &Address, tip: Hash) -> Option<TemplateInfo> {
        let cache = self.templates.lock().ok()?;
        cache.get(miner).filter(|c| c.tip == tip).map(|c| c.info.clone())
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
            cache.remove(&miner);
            let bytes = borsh::object_length(&info.transactions).unwrap_or(0)
                + borsh::object_length(&info.share_payouts).unwrap_or(0);
            let entries: Vec<_> = cache.iter().map(|(k, c)| (*k, c.at, c.bytes)).collect();
            for old in oldest_to_drop(&entries, bytes, TEMPLATE_CACHE_CAP, TEMPLATE_CACHE_BYTES) {
                cache.remove(&old);
            }
            cache.insert(miner, CachedTemplate { at: Instant::now(), tip, paid_pool, info: info.clone(), bytes });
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

    fn not_started(&self) -> bool {
        self.node.lock().is_ok_and(|n| !n.chain.has_started(now()))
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
        self.template_for(miner, None)
    }

    fn template_for(&self, miner: Address, client: Option<IpAddr>) -> Result<TemplateInfo, RpcError> {
        // The lock is taken first on purpose: the miners that wait for it behind one that builds the same template find it
        // in the cache when their turn comes, so a burst of streams costs one build per miner, not one per stream.
        let mut node = self.lock()?;
        // No work before the genesis time: a block or a share made from it would be refused anyway.
        if !node.chain.has_started(now()) {
            return Err(RpcError::rejected("the chain has not started yet"));
        }
        self.check_in_step(node.chain.height(), node.chain.tip_work())?;
        let tip = node.chain.tip_hash();
        let paid_pool = node.open_round_pool();
        if let Some(info) = self.reuse_template(&miner, tip, paid_pool) {
            return Ok(info);
        }
        let sharer = node.shares.sharers.contains_key(&miner);
        let held = self.last_template(&miner, tip);
        let Some(drawn) = self.draw_template_build(client, sharer, held.is_some()) else {
            // A miner that already has work on this tip keeps it: its stream stays open.
            if let Some(info) = held {
                return Ok(info);
            }
            return Err(RpcError {
                code: swanomaly_rpc::codes::RATE_LIMITED,
                message: "too many templates for new addresses: try again in a few seconds".into(),
            });
        };
        let built = Instant::now();
        let assembled = node.template_and_shares(miner, now()).map_err(|e| RpcError::internal(e.to_string()));
        if let Ok((a, _)) = &assembled {
            node.drop_refused(a);
        }
        if let Ok(mut budget) = self.build_budget.lock() {
            budget.charge(drawn, client, built.elapsed());
        }
        let (a, share_payouts) = assembled?;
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
        self.submit_share_from(share, None)
    }

    fn submit_share_from(&self, share: ShareLeaf, client: Option<IpAddr>) -> Result<(Hash, String), RpcError> {
        let commitment = share.commitment().map_err(|_| RpcError::params("share does not encode"))?;
        let source = client.and_then(source_of);
        let mut admission = self.share_gate.admit(source).map_err(|why| self.turned_away(why))?;
        let outcome = match self.precheck_share(&share) {
            Ok(Precheck::Settled(status)) => Ok(status),
            Ok(Precheck::Replay(job)) => {
                admission.take_place(SHARE_WAIT).map_err(|why| self.turned_away(why))?;
                self.replay_share(&job, share, true)
            }
            Err(e) => Err(e),
        };
        // Counted while the place is held, so that the next share of this source sees the count.
        self.count_share(source, &outcome);
        drop(admission);
        let status = outcome.map_err(|e| RpcError::rejected(e.to_string()))?;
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
        let mut out = Overlay::new(node.chain.store()).sponsorships().map_err(|e| RpcError::internal(e.to_string()))?;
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

    fn model(&self, table_id: u32, height: Option<u64>) -> Result<serde_json::Value, RpcError> {
        let node = self.lock()?;
        let internal = |e: swanomaly_state::StateError| RpcError::internal(e.to_string());
        let overlay = Overlay::new(node.chain.store());
        let tip = node.chain.height();
        let at = height.unwrap_or(tip);
        let gone = || RpcError::params("this height is above the tip or no longer kept by this node");
        let block_hash = node.chain.hash_at(at).ok_or_else(gone)?;
        // Past heights come from the undo records (the value an entry had before the next block that wrote it).
        let past = |key: StateKey| node.chain.value_after(&key, at).map_err(|e| RpcError::internal(e.to_string()));
        let corrupt = |_| RpcError::internal("a stored record does not decode");
        let model: ModelRecord = match past(StateKey::model(table_id))?.ok_or_else(gone)? {
            Some(bytes) => borsh::from_slice(&bytes).map_err(corrupt)?,
            None => return Err(RpcError::params("this table has no model")),
        };
        let held: Option<HeldoutRecord> = past(StateKey::heldout(table_id))?
            .ok_or_else(gone)?
            .map(|bytes| borsh::from_slice(&bytes).map_err(corrupt))
            .transpose()?;
        let training_only = overlay.table(table_id).map_err(internal)?.is_some_and(|t| t.entry.base_weight == 0);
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
            "height": at,
            "block_hash": hex::encode(block_hash),
            "table_id": table_id,
            "training_only": training_only,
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
#[allow(clippy::struct_excessive_bools, reason = "independent switches of the node")]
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
    /// Inbound p2p connections accepted; `None` keeps the default of the p2p layer (125).
    pub max_inbound: Option<u32>,
    /// Publish to the mesh peers only (`P2pConfig::flood_publish` false).
    pub mesh_publish: bool,
    /// Bootnodes.
    pub bootnodes: Vec<Multiaddr>,
    /// Keep one p2p connection with each peer instead of TCP and QUIC: the node a miner runs for itself (`run --supervised`).
    pub single_link: bool,
    /// Ask to be reachable by other nodes; `None` (the default) asks nothing of any router and announces nothing.
    pub help: Option<HelpNetwork>,
    /// Ceiling on the sync answers given to peers, MB per hour; `None`: no ceiling beyond the per-peer budgets.
    pub serve_limit_mb_per_hour: Option<u32>,
    /// DNS seed domains, queried when no boot node is known, listening or not (§6.17); `None` uses the network's.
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
    /// Directory with the real-data files (ADR 0146); those of the models of the genesis are read at start.
    pub real_data_dir: Option<PathBuf>,
    /// Operator override: hand out mining work even while the peers show that the node is catching up.
    pub mine_while_behind: bool,
}

/// How a node behind a home router asks to be reachable. Only the peer-to-peer listen ports are concerned.
#[derive(Debug, Clone, Default)]
pub struct HelpNetwork {
    /// Ask the router (`UPnP`) to forward the listen ports.
    pub upnp: bool,
    /// The port is forwarded by hand on the router: announce the public address the peers see, with this port.
    pub announce_port: Option<u16>,
    /// Told where the request stands.
    pub reach: Option<watch::Sender<Reach>>,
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
/// Bodies refused by the only peer left to ask are asked again after this long. A peer serves a burst and then `PEER_REFILL` units a second,
/// so a node that downloads faster than that is refused in the ordinary course of a first sync; waiting for `BODY_TIMEOUT` then cost 30 to 45 s
/// each time. It is shorter than the time a peer takes to earn a full burst, so nothing of what the peer offers is lost.
const BODY_RETRY: std::time::Duration = std::time::Duration::from_secs(3);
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

/// A peer's status counts towards `Synced` for this long. An idle node asks again every `SYNC_TICK`; a link that dropped without
/// a word keeps its connection open for a long while, and its last answer must not vouch for the tip.
const STATUS_FRESH: Duration = Duration::from_secs(60);

/// Where a supervised node stands against its peers (`run --supervised`): the miner that runs it mines only while it is `Synced`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    /// No peer is connected: nothing says the local tip is the network's.
    NoPeers,
    /// Waiting for a peer's status, or downloading what a peer is ahead by.
    Syncing,
    /// No connected peer is ahead.
    Synced,
}

/// The sync figures of a node, as a supervised node writes them to its standard output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncStatus {
    /// Whether the node is in step.
    pub state: SyncState,
    /// Height of the local tip.
    pub height: u64,
    /// Highest height a connected peer announced (never below `height`).
    pub best_height: u64,
    /// Connected peers.
    pub peers: usize,
}

impl SyncStatus {
    /// The status line read by the supervising program (`swanomaly-miner`, module `node`).
    #[must_use]
    pub fn line(&self) -> String {
        let state = match self.state {
            SyncState::NoPeers => "no_peers",
            SyncState::Syncing => "syncing",
            SyncState::Synced => "synced",
        };
        format!("sync state={state} height={} best={} peers={}", self.height, self.best_height, self.peers)
    }
}

/// A peer whose claim a sync could not back is in doubt for this long the first time, twice as long each time after, up to
/// `DOUBT_MAX`: its claim is ignored and no sync starts from it, so that it cannot keep the node away from honest peers.
#[cfg(not(test))]
const DOUBT_FIRST: Duration = Duration::from_secs(60);
#[cfg(test)]
const DOUBT_FIRST: Duration = Duration::from_secs(2);
const DOUBT_MAX: Duration = Duration::from_secs(300);
/// Peers remembered as doubted: identities are free to make, memory is not.
const DOUBTED_CAP: usize = 1024;

#[derive(Debug)]
struct Doubt {
    until: Instant,
    strikes: u32,
    /// Set after a stall, which may pass: once the doubt is over the peer is tried again, even if no tip has moved.
    retry: bool,
}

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
    /// The last blocks a sync added to the best chain (see `behind`).
    adopted: Progress,
    /// Peers whose claim a sync could not back (see `DOUBT_FIRST`).
    doubted: BTreeMap<swanomaly_p2p::PeerId, Doubt>,
    /// For each peer, the (peer tip, our tip) pair of the last sync started from its status: the same pair is not tried twice, so that a
    /// peer whose branch cannot be adopted (beyond the guard, refused, not linking) is asked once and not at every tick.
    attempted: BTreeMap<swanomaly_p2p::PeerId, (Hash, Hash)>,
    /// What each peer has asked of us lately.
    budgets: PeerBudgets,
    /// The upload ceiling, when the node has one.
    upload: Option<UploadBudget>,
    /// Peers that could not serve the bodies we asked for, and when (see `COLD_PEER`).
    cold: BTreeMap<swanomaly_p2p::PeerId, Instant>,
    /// The last status of each connected peer on our genesis: (height, tip, chain work, when it came).
    statuses: BTreeMap<swanomaly_p2p::PeerId, (u64, Hash, U256, Instant)>,
    /// When each connected peer first reported.
    heard_since: BTreeMap<swanomaly_p2p::PeerId, Instant>,
    /// Queued bodies that a peer was asked for and did not send: they are asked of the source of the sync next.
    missed: std::collections::BTreeSet<Hash>,
    /// Set when the only peer left to ask sent no body: when to ask again, when it refused, and which peer. No body is asked for meanwhile.
    retry: Option<(Instant, Instant, swanomaly_p2p::PeerId)>,
}

impl NetState {
    pub(crate) fn idle(&self) -> bool {
        self.queue.is_empty() && self.requested.is_empty() && self.received.is_empty()
    }

    /// Where the node stands, for the program that supervises it. It follows the work guard (see `behind`): `held` is what the
    /// guard says now, so a claim by itself never makes a node "syncing", and neither does a sync that a claim started. The one
    /// thing added is a lost link: an idle node that has had no status of any peer for `STATUS_FRESH` cannot vouch for its tip.
    pub(crate) fn sync_status(&self, height: u64, held: bool) -> SyncStatus {
        // While a sync runs no status is asked for, so old ones say nothing about the link then.
        let lost =
            self.sync_peer.is_none() && self.idle() && self.statuses.values().all(|s| s.3.elapsed() >= STATUS_FRESH);
        let state = if self.peers.is_empty() {
            SyncState::NoPeers
        } else if self.statuses.is_empty() || lost || held {
            SyncState::Syncing
        } else {
            SyncState::Synced
        };
        // A claim is believed only as far as the guard believes it: the supervisor pauses at once when the node is far behind.
        let best_height =
            if held { self.claims().peers.iter().map(|c| c.height).fold(height, u64::max) } else { height };
        SyncStatus { state, height, best_height, peers: self.peers.len() }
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
            self.missed.insert(*hash);
        }
        let mut all: Vec<(u64, Hash)> = back.into_iter().chain(self.queue.drain(..)).collect();
        all.sort_unstable();
        all.dedup();
        self.queue = all.into();
    }

    /// Test helpers: set up a download in flight and read what the sync decided.
    #[cfg(all(test, feature = "devnet"))]
    pub(crate) fn test_add_peer(&mut self, peer: swanomaly_p2p::PeerId) {
        self.peers.insert(peer);
    }
    #[cfg(all(test, feature = "devnet"))]
    pub(crate) fn test_request(&mut self, height: u64, hash: Hash, peer: swanomaly_p2p::PeerId) {
        self.requested.insert(hash, (height, peer, Instant::now()));
    }
    #[cfg(all(test, feature = "devnet"))]
    pub(crate) fn test_state(
        &mut self,
        peer: swanomaly_p2p::PeerId,
    ) -> (bool, usize, usize, Vec<swanomaly_p2p::PeerId>) {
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
        self.retry = None;
        self.queue.clear();
        self.missed.clear();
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

    /// What the peers claim and what the syncs have shown, for the work guard.
    fn claims(&self) -> Claims {
        Claims {
            peers: self
                .statuses
                .iter()
                .filter(|(peer, _)| !self.is_doubted(**peer))
                .map(|(_, (height, _, work, _))| Claim { height: *height, work: *work })
                .collect(),
            progress: self.adopted,
            heard: !self.statuses.is_empty(),
        }
    }

    fn is_doubted(&self, peer: swanomaly_p2p::PeerId) -> bool {
        self.doubted.get(&peer).is_some_and(|d| Instant::now() < d.until)
    }

    /// `peer` claimed a chain that the sync with it did not deliver.
    fn doubt(&mut self, peer: swanomaly_p2p::PeerId) {
        let now = Instant::now();
        if !self.doubted.contains_key(&peer) && self.doubted.len() >= DOUBTED_CAP {
            let oldest = self.doubted.iter().min_by_key(|(_, d)| d.until).map(|(p, _)| *p);
            if let Some(p) = oldest {
                self.doubted.remove(&p);
            }
        }
        let entry = self.doubted.entry(peer).or_insert(Doubt { until: now, strikes: 0, retry: false });
        entry.strikes = entry.strikes.saturating_add(1);
        let length = DOUBT_FIRST.saturating_mul(1 << (entry.strikes - 1).min(8)).min(DOUBT_MAX);
        (entry.until, entry.retry) = (now + length, false);
        tracing::debug!(%peer, strikes = entry.strikes, seconds = length.as_secs(), "a peer did not back its claim");
    }

    /// `peer` stopped answering in the middle of a sync: doubted like any claim not backed, and tried again afterwards.
    fn doubt_stalled(&mut self, peer: swanomaly_p2p::PeerId) {
        self.doubt(peer);
        if let Some(doubt) = self.doubted.get_mut(&peer) {
            doubt.retry = true;
        }
    }

    /// Ends the current sync: the peer backed its claim if our chain now has at least the work it claimed.
    fn conclude_sync(&mut self, our_work: U256) {
        let Some(peer) = self.sync_peer.take() else { return };
        match self.statuses.get(&peer) {
            Some((_, _, work, _)) if *work > our_work => self.doubt(peer),
            Some(_) => {
                self.doubted.remove(&peer);
                self.adopted.clear();
            }
            None => {}
        }
    }

    /// The peer to sync from next, with the height and tip it claims, among those that claim more work than ours and have not been
    /// tried from our tip: the one with the fewest unbacked claims, then the one heard from longest. Not the first to answer: liars
    /// answer as fast as they like, and would otherwise take every turn from an honest peer.
    fn next_source(&self, our_work: U256, our_tip: Hash) -> Option<(swanomaly_p2p::PeerId, u64, Hash)> {
        self.statuses
            .iter()
            .filter(|(peer, (_, tip, work, _))| {
                *work > our_work && !self.is_doubted(**peer) && self.attempted.get(peer) != Some(&(*tip, our_tip))
            })
            .min_by_key(|(peer, _)| {
                (self.doubted.get(peer).map_or(0, |d| d.strikes), self.heard_since.get(peer).copied())
            })
            .map(|(peer, (height, tip, _, _))| (*peer, *height, *tip))
    }

    /// Lets the peers whose doubt is over be tried again.
    fn end_doubts(&mut self, now: Instant) {
        for (peer, doubt) in &mut self.doubted {
            if doubt.retry && now >= doubt.until {
                doubt.retry = false;
                self.attempted.remove(peer);
            }
        }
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

/// Spreads queued body downloads over every connected peer. A body that one did not send is asked of the peer the sync is with, which said it
/// has it: otherwise peers that never answer hold up the sync of an honest one, and it is the honest one that is blamed for the stall.
async fn request_bodies(net: &mut NetState, commands: &mpsc::Sender<Command>) {
    if net.retry.is_some() {
        return;
    }
    while net.requested.len() < BODY_BATCH * BODY_BATCHES_IN_FLIGHT && !net.queue.is_empty() && !net.peers.is_empty() {
        let peers = net.body_peers();
        let batch: Vec<(u64, Hash)> = (0..BODY_BATCH).map_while(|_| net.queue.pop_front()).collect();
        let source = net.sync_peer.filter(|p| net.peers.contains(p) && !net.cold.contains_key(p));
        let peer = match source {
            Some(source) if batch.iter().any(|(_, hash)| net.missed.contains(hash)) => source,
            _ => {
                net.next_peer = net.next_peer.wrapping_add(1);
                peers[net.next_peer.wrapping_sub(1) % peers.len()]
            }
        };
        let now = std::time::Instant::now();
        for (h, hash) in &batch {
            net.requested.insert(*hash, (*h, peer, now));
        }
        let hashes = batch.iter().map(|(_, hash)| *hash).collect();
        let _ = commands.send(Command::Request { peer, request: SyncRequest::BlocksByHash { hashes } }).await;
    }
}

/// Asks again for what the throttling peer refused (see `BODY_RETRY`). Requests sent after the refusal keep waiting for their answer. Peers put
/// aside meanwhile are asked again: a refusal for the budget looks the same as not holding the bodies.
async fn on_body_retry(net: &mut NetState, commands: &mpsc::Sender<Command>) {
    let Some((_, refused_at, peer)) = net.retry.take() else { return };
    net.requeue(|p, at| *p == peer && at <= refused_at);
    net.cold.clear();
    request_bodies(net, commands).await;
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
        match shared.accept(block, false) {
            Err(e) => {
                tracing::warn!(error = %e, height, %sender, "block refused during sync");
                if let Some(source) = net.sync_peer {
                    net.doubt(source);
                }
                net.reset();
                return is_bad_body(&e).then_some(sender);
            }
            // Only blocks that join the best chain count: they were validated in full. A block of a side branch was not.
            Ok(Accepted::Extended { .. } | Accepted::Reorganised { .. }) => {
                net.adopted.note(Instant::now());
                // At once: a long batch must not leave the work guard with what was known before it.
                shared.note_claims(net);
            }
            Ok(Accepted::SideChain { .. } | Accepted::AlreadyKnown | Accepted::Orphan { .. }) => {}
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
    let status = matches!(request, SyncRequest::Status);
    let response = match net.budgets.admit(peer, request_cost(&request), asked) {
        // Above the upload ceiling the peer is answered empty and asks another one; a status costs next to nothing.
        Admission::Serve if !status && net.upload.as_mut().is_some_and(|u| !u.open(asked)) => empty_answer(&request),
        Admission::Serve => {
            let response = answer(shared, request).await;
            if let (Some(upload), Some(response), false) = (net.upload.as_mut(), &response, status) {
                upload.charge(answer_bytes(response));
            }
            response
        }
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
            net.statuses.remove(&peer);
            net.heard_since.remove(&peer);
            net.requeue(|p, _| *p == peer);
            if net.sync_peer == Some(peer) {
                net.sync_peer = None;
            }
            request_bodies(net, commands).await;
            shared.note_claims(net);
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
                Ok(Accepted::Orphan { .. }) if net.idle() && net.sync_peer.is_none() && !net.is_doubted(from) => {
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
        Event::Share { id, from, source, data } => {
            let source = source.and_then(source_of);
            match ShareLeaf::try_from_slice(&data) {
                Ok(leaf) => shared.queue_network_share(commands, id, from, source, leaf),
                Err(_) => {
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
            // With nothing queued, it did not even send headers. With bodies queued, it stays the source of the sync, so that a sync that
            // stops here is held against it.
            if net.sync_peer == Some(peer) && net.idle() {
                net.doubt(peer);
                net.sync_peer = None;
            }
            net.peer_has_no_bodies(peer);
            // At once, not at the next tick: a sync with nothing connecting is dropped after `SYNC_STALE`.
            if net.sync_peer.is_some_and(|source| source != peer) {
                request_bodies(net, commands).await;
            }
            shared.note_claims(net);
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
            net.statuses.insert(peer, (height, tip, U256::from_be_bytes(tip_work), Instant::now()));
            net.heard_since.entry(peer).or_insert_with(Instant::now);
            let tried = net.attempted.get(&peer) == Some(&(tip, our_tip));
            // A peer is ahead when its branch has more work than ours, whatever its height: with a varying difficulty a branch of fewer
            // blocks can weigh more (§6.9). Equal work is not ahead (ties stay with the first seen branch).
            let ahead = U256::from_be_bytes(tip_work) > our_work;
            tracing::debug!(%peer, peer_height = height, our_height = ours, ahead, tried, idle = net.idle(), sync_peer = ?net.sync_peer, "status of a peer");
            if net.sync_peer.is_none()
                && net.idle()
                && let Some((source, height, tip)) = net.next_source(our_work, our_tip)
            {
                net.attempted.insert(source, (tip, our_tip));
                // A new sync gives its source a fresh chance for bodies.
                net.cold.remove(&source);
                if height > ours {
                    net.lookback = 0;
                    ask_headers(net, commands, source, ours + 1).await;
                } else {
                    // At our height or below it, with more work: its tip is on a fork. Ask from its tip; the step-back search that follows
                    // is measured from our tip like any other (the first step is the distance between the two tips).
                    net.lookback = ours - height;
                    ask_headers(net, commands, source, height.max(1)).await;
                }
            }
        }
        SyncResponse::Headers(headers) => {
            if net.sync_peer != Some(peer) {
                return;
            }
            let mut waiting = false;
            if headers.is_empty() {
                net.conclude_sync(our_work);
            } else if queue_headers(shared, net, &headers) {
                net.lookback = 0;
            } else {
                // Not linked to our chain: the peer is on another branch that forked below our tip. Look further back, step by step, up to
                // the guard: past it a reorganisation is refused anyway and waits for the operator (§6.9).
                net.clear_transfers();
                let furthest = guard.min(ours);
                if net.lookback >= furthest {
                    tracing::warn!(%peer, lookback = net.lookback, "the headers of the peer never link to our chain within the guard; not following it");
                    net.doubt(peer);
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
                net.conclude_sync(our_work);
            }
        }
        SyncResponse::Blocks(blocks) => {
            let mut orphan = false;
            let mut of_the_sync = false;
            if blocks.is_empty() && net.requested.values().any(|(_, p, _)| *p == peer) {
                // Asked for bodies, it sent none: it does not hold them (or it is throttling us). With another peer to ask, ask the others, now and
                // for the next minutes; with none, ask again shortly (asking the same peer again at once would only be refused).
                if net.has_other_warm_peer(peer) {
                    tracing::debug!(%peer, "a peer sent no body of those asked; asking the others");
                    net.peer_has_no_bodies(peer);
                } else if net.retry.is_none() {
                    tracing::debug!(%peer, "no peer sends the bodies asked for; asking again shortly");
                    let now = Instant::now();
                    net.retry = Some((now + BODY_RETRY, now, peer));
                }
            }
            // Blocks nobody asked for: a few are normal (the peer's tip), more are not, and each costs a check. At most a batch is looked at.
            let mut unasked = 0usize;
            for raw in blocks {
                let Ok(block) = Block::try_from_slice(&raw) else { continue };
                let Ok(hash) = block.header.hash() else { continue };
                if let Some((h, _, _)) = net.requested.remove(&hash) {
                    of_the_sync = true;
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
            let (height, work) = shared.lock().map_or((ours, our_work), |n| (n.chain.height(), n.chain.tip_work()));
            if orphan && net.idle() && net.sync_peer.is_none() && !net.is_doubted(peer) {
                // A block of the peer whose parent we do not know: find the fork point with that peer's headers.
                net.lookback = 0;
                ask_headers(net, commands, peer, height + 1).await;
            } else if net.idle()
                && height < net.target
                && let Some(p) = net.sync_peer
            {
                ask_headers(net, commands, p, height + 1).await;
            } else if net.idle() {
                // A block nobody asked for says nothing about the sync that is waiting for headers.
                if of_the_sync {
                    net.conclude_sync(work);
                } else {
                    net.sync_peer = None;
                }
            }
        }
        // Only a fast-syncing node asks for snapshots (fast_sync.rs).
        SyncResponse::Snapshots(_) | SyncResponse::Chunk { .. } => {}
    }
    shared.note_claims(net);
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
        if let Some(peer) = net.sync_peer {
            net.doubt_stalled(peer);
        }
        net.reset();
    }
    net.end_doubts(now);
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
    // While a sync runs, the peers whose last status is getting old are still asked (their answer starts nothing then), so that
    // a long or stalled sync does not look like a lost link.
    if net.sync_peer.is_some() || !net.idle() {
        for (&peer, status) in &net.statuses {
            if Some(peer) != net.sync_peer && status.3.elapsed() >= STATUS_FRESH / 2 {
                let _ = commands.send(Command::Request { peer, request: SyncRequest::Status }).await;
            }
        }
    }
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

/// Starts P2P when the node listens, knows a peer or has DNS seeds: boot nodes from the command line or the network's list, DNS
/// seeds behind them (with boot nodes they are dialled only while no peer is connected; also without a listen address: the node
/// then only dials out), on the mainnet the peers kept from earlier runs, and the optional AS map (§6.17). With the handle:
/// whether there are peers to dial.
async fn start_p2p(config: &NodeConfig, chain_id: u32) -> anyhow::Result<(Option<swanomaly_p2p::P2pHandle>, bool)> {
    use crate::network_defaults::{boot_nodes, dns_seeds, ports, resolve_seeds};
    let net = Network::from_chain_id(chain_id);
    let mut bootnodes = config.bootnodes.clone();
    if bootnodes.is_empty() {
        bootnodes = net.map_or(&[][..], boot_nodes).iter().filter_map(|s| s.parse().ok()).collect();
    }
    // Operator recovery (SWANOMALY_RECOVERY_REWIND) runs alone on purpose: no seed and no kept peer.
    let alone = std::env::var_os("SWANOMALY_RECOVERY_REWIND").is_some();
    let seeds = if alone {
        Vec::new()
    } else {
        let domains = config
            .dns_seeds
            .clone()
            .unwrap_or_else(|| net.map_or_else(Vec::new, |n| dns_seeds(n).iter().map(ToString::to_string).collect()));
        resolve_seeds(&domains, net.map_or(0, |n| ports(n).p2p)).await
    };
    if config.p2p_listen.is_empty() && bootnodes.is_empty() && seeds.is_empty() {
        return Ok((None, false));
    }
    let dials = !bootnodes.is_empty() || !seeds.is_empty();
    let mut p2p_config = P2pConfig::new(chain_id, load_identity(&config.data_dir.join("p2p-identity"))?);
    p2p_config.listen.clone_from(&config.p2p_listen);
    p2p_config.flood_publish = !config.mesh_publish;
    if let Some(n) = config.max_inbound {
        p2p_config.max_inbound = n;
    }
    if config.single_link {
        p2p_config.max_per_peer = 1;
    }
    if let Some(help) = &config.help {
        anyhow::ensure!(
            !p2p_config.listen.is_empty(),
            "a node that asks to be reachable needs a listen address (--p2p)"
        );
        p2p_config.upnp = help.upnp;
        p2p_config.announce_port = help.announce_port;
    }
    p2p_config.bootnodes = bootnodes;
    p2p_config.seeds = seeds;
    if net == Some(Network::Mainnet) && !alone {
        p2p_config.peer_file = Some(config.data_dir.join("peers-seen"));
    }
    if let Some(path) = &config.asmap {
        let text = std::fs::read_to_string(path).map_err(|e| anyhow::anyhow!("asmap {}: {e}", path.display()))?;
        let map = swanomaly_p2p::asmap::AsMap::parse(&text)?;
        tracing::info!(prefixes = map.len(), "asmap loaded: outbound peers spread across autonomous systems");
        p2p_config.asmap = Some(Arc::new(map));
    }
    let handle = swanomaly_p2p::spawn(p2p_config)?;
    tracing::info!(peer_id = %handle.peer_id, "p2p started");
    Ok((Some(handle), dials))
}

/// Sends the sync figures to `status` when they changed.
fn report_sync(shared: &Shared, net: &NetState, status: &watch::Sender<SyncStatus>) {
    let Ok((height, work)) = shared.lock().map(|n| (n.chain.height(), n.chain.tip_work())) else {
        return;
    };
    let new = net.sync_status(height, shared.held(height, work).is_some());
    status.send_if_modified(|old| std::mem::replace(old, new) != new);
}

/// Runs the node until Ctrl-C.
pub async fn run(config: NodeConfig) -> anyhow::Result<()> {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    run_until(config, ctrl_c, None).await
}

/// [`run`] until `stop` completes; `status`, when given, follows the node's sync figures once a second.
#[allow(clippy::too_many_lines, reason = "one listener block per optional service, kept in start-up order")]
pub async fn run_until(
    config: NodeConfig,
    stop: impl std::future::Future<Output = ()>,
    status: Option<watch::Sender<SyncStatus>>,
) -> anyhow::Result<()> {
    tokio::pin!(stop);
    std::fs::create_dir_all(&config.data_dir)?;
    let (chain_id, genesis_hash, start_height) = {
        let node = Node::open(&config.data_dir, config.genesis.as_ref())?;
        (node.chain.chain_id(), node.chain.genesis_hash(), node.chain.height())
    };
    let (mut p2p, dials) = start_p2p(&config, chain_id).await?;
    if let (Some(h), Some(out)) = (p2p.as_ref(), config.help.as_ref().and_then(|help| help.reach.clone())) {
        let mut reach = h.reach.clone();
        tokio::spawn(async move {
            loop {
                out.send_replace(*reach.borrow_and_update());
                if reach.changed().await.is_err() {
                    break;
                }
            }
        });
    }

    // Fast sync (§6.18): headers to the trusted checkpoint, then its snapshot, before the chain
    // opens; the peers connected meanwhile go to normal sync.
    let mut handover = Vec::new();
    if let Some(checkpoint) = config.fast_sync
        && start_height < checkpoint.height
    {
        let handle = p2p.as_mut().ok_or_else(|| anyhow::anyhow!("fast sync needs peers: pass --bootnode or --p2p"))?;
        let chain_dir = config.data_dir.join("chain");
        handover = tokio::select! {
            peers = crate::fast_sync::bootstrap(&chain_dir, genesis_hash, chain_id, checkpoint, handle) => peers?,
            () = &mut stop => return Ok(()),
        };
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
        if let Some(dir) = &config.real_data_dir {
            let needed = crate::train::real_data_missing(versions.iter().copied());
            swanomaly_mined_train::real::install_tables(dir, &needed)
                .map_err(|e| anyhow::anyhow!("real-data files: {e}"))?;
            tracing::info!(dir = %dir.display(), tables = ?needed, "real-data files installed");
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
        .with_snapshot_interval(config.snapshot_interval)
        .with_mine_while_behind(config.mine_while_behind);
    let shared = if dials { shared.with_startup_hold(crate::behind::STARTUP_HOLD) } else { shared };
    // On the mainnet a node with peers to reach hands out no work while it has none: it would mine a chain of its own.
    let shared = if dials && Network::from_chain_id(chain_id) == Some(Network::Mainnet) {
        shared.with_peer_required()
    } else {
        shared
    };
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
    let mut net = NetState {
        upload: config.serve_limit_mb_per_hour.map(|mb| UploadBudget::new(mb, Instant::now())),
        ..NetState::default()
    };
    if let Some(h) = p2p.as_ref() {
        for peer in handover {
            shared.peers.fetch_add(1, Ordering::Relaxed);
            net.peers.insert(peer);
            let _ = h.commands.send(Command::Request { peer, request: SyncRequest::Status }).await;
        }
    }
    let mut sync_ticker = tokio::time::interval(SYNC_TICK);
    let mut status_ticker = tokio::time::interval(Duration::from_secs(1));
    let mut rng = StdRng::from_rng(&mut rand::rng());
    loop {
        let retry = net.retry.map(|(due, _, _)| tokio::time::Instant::from_std(due));
        tokio::select! {
            () = &mut stop => break,
            () = async { match retry { Some(due) => tokio::time::sleep_until(due).await, None => std::future::pending().await } }, if p2p.is_some() => {
                if let Some(h) = p2p.as_ref() {
                    let commands = h.commands.clone();
                    on_body_retry(&mut net, &commands).await;
                }
            }
            _ = status_ticker.tick(), if status.is_some() => {
                if let Some(status) = &status {
                    report_sync(&shared, &net, status);
                }
            }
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
                    shared.note_claims(&net);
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
    // The forwarding the router was asked for is removed before the process ends (a killed node's lapses within an hour).
    if let (Some(h), Some(_)) = (p2p.as_ref(), config.help.as_ref()) {
        let (done, closed) = tokio::sync::oneshot::channel();
        if h.commands.send(Command::CloseRouter(done)).await.is_ok() {
            let _ = tokio::time::timeout(Duration::from_secs(5), closed).await;
        }
    }
    // The queued shares are not worth replaying once the node stops, and their worker would hold the database open.
    shared.share_gate.clear_queue();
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
    use swanomaly_p2p::{Event, SyncRequest, SyncResponse};

    #[derive(Default)]
    struct Hooks {
        deaf_to_blocks: bool,
        deaf_to_status: bool,
        served: BTreeMap<&'static str, u64>,
    }

    static HOOKS: Mutex<BTreeMap<PathBuf, Hooks>> = Mutex::new(BTreeMap::new());

    /// While `lost` is true the node in `dir` drops every block it receives by gossip.
    #[cfg_attr(not(feature = "devnet"), allow(dead_code, reason = "used by the devnet-gated tests only"))]
    pub(crate) fn lose_block_gossip(dir: &Path, lost: bool) {
        HOOKS.lock().unwrap().entry(dir.to_path_buf()).or_default().deaf_to_blocks = lost;
    }

    /// While `lost` is true the node in `dir` drops every status its peers answer with, so it learns nothing of their chains.
    #[cfg_attr(not(feature = "devnet"), allow(dead_code, reason = "used by the devnet-gated tests only"))]
    pub(crate) fn lose_status(dir: &Path, lost: bool) {
        HOOKS.lock().unwrap().entry(dir.to_path_buf()).or_default().deaf_to_status = lost;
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
        lost || (hooks.deaf_to_status && matches!(event, Event::Response { response: SyncResponse::Status { .. }, .. }))
    }
}

#[cfg(test)]
mod sync_status_tests {
    use super::*;

    const TIP: Hash = [1; 32];

    fn state(net: &NetState) -> SyncState {
        net.sync_status(10, false).state
    }

    #[test]
    fn a_supervised_node_is_held_by_the_work_guard_and_by_a_lost_link_only() {
        let peer = swanomaly_p2p::PeerId::random();
        let mut net = NetState::default();
        assert_eq!(state(&net), SyncState::NoPeers);
        net.peers.insert(peer);
        assert_eq!(state(&net), SyncState::Syncing, "no status yet");
        net.statuses.insert(peer, (10, TIP, U256::from(100u8), Instant::now()));
        assert_eq!(state(&net), SyncState::Synced);
        // Claims of a far heavier chain, from one peer or from most of them, hold nothing back by themselves.
        for _ in 0..3 {
            let liar = swanomaly_p2p::PeerId::random();
            net.peers.insert(liar);
            net.statuses.insert(liar, (1_000_000, TIP, U256::MAX, Instant::now()));
        }
        assert_eq!(state(&net), SyncState::Synced);
        // Nor does a sync such a claim started.
        net.sync_peer = Some(peer);
        assert_eq!(state(&net), SyncState::Synced);
        net.sync_peer = None;
        // The guard's word holds it, and only then are the peers' heights shown as the network's.
        assert_eq!(net.sync_status(10, false).best_height, 10);
        assert_eq!(net.sync_status(10, true).state, SyncState::Syncing);
        assert_eq!(net.sync_status(10, true).best_height, 1_000_000);
        // Old answers vouch for nothing: the link may be gone while the connection still looks open.
        if let Some(old) = Instant::now().checked_sub(STATUS_FRESH) {
            net.statuses.values_mut().for_each(|s| s.3 = old);
            assert_eq!(state(&net), SyncState::Syncing);
        }
    }

    #[test]
    fn the_status_line_is_the_one_the_miner_reads() {
        let s = SyncStatus { state: SyncState::Syncing, height: 3, best_height: 9, peers: 2 };
        assert_eq!(s.line(), "sync state=syncing height=3 best=9 peers=2");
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

/// The work guard against peers that lie, stall or vanish.
#[cfg(test)]
#[cfg(feature = "devnet")]
#[path = "tests_guard.rs"]
mod guard_tests;

#[cfg(test)]
mod upload_budget_tests {
    use super::*;

    #[test]
    fn what_is_given_away_is_held_to_the_hourly_ceiling() {
        let start = Instant::now();
        let mut budget = UploadBudget::new(200, start);
        // A quarter of an hour of the ceiling at once, then nothing until it has been earned again.
        assert!(budget.open(start));
        budget.charge(50_000_000);
        assert!(!budget.open(start));
        assert!(budget.open(start + Duration::from_secs(60)));
        budget.charge(100_000_000);
        assert!(!budget.open(start + Duration::from_secs(600)));
        assert!(budget.open(start + Duration::from_secs(2_000)));
        // Idle hours do not pile up beyond that quarter of an hour.
        assert!(budget.open(start + Duration::from_secs(100_000)));
        assert_eq!(budget.left, 50_000_000);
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

#[cfg(test)]
mod join_tests {
    use super::*;

    fn lone_config(dir: &std::path::Path, seed: &str) -> NodeConfig {
        NodeConfig {
            data_dir: dir.to_path_buf(),
            genesis: None,
            rpc: None,
            grpc: None,
            trusted_proxies: swanomaly_rpc::TrustedProxies::none(),
            metrics: None,
            p2p_listen: Vec::new(),
            max_inbound: None,
            single_link: false,
            mesh_publish: false,
            help: None,
            serve_limit_mb_per_hour: None,
            bootnodes: Vec::new(),
            dns_seeds: Some(vec![seed.into()]),
            asmap: None,
            fast_sync: None,
            snapshot_interval: 1,
            devnet: None,
            produce_every: None,
            leave_to_miners: Vec::new(),
            schedule_time: true,
            real_data_dir: None,
            mine_while_behind: false,
            reorg_guard: 720,
            prune: false,
        }
    }

    /// A node whose only boot node does not answer joins through a DNS seed.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_node_whose_bootnode_is_down_joins_through_a_seed() {
        let dir = tempfile::tempdir().unwrap();
        // The seed: chain 1 is the mainnet, whose seeds are dialled on port 18600.
        let identity = load_identity(&dir.path().join("seed-identity")).unwrap();
        let mut seed_config = P2pConfig::new(1, identity);
        seed_config.listen = vec!["/ip4/127.0.0.1/tcp/18600".parse().unwrap()];
        let seed = swanomaly_p2p::spawn(seed_config).unwrap();

        let mut config = lone_config(&dir.path().join("node"), "127.0.0.1");
        std::fs::create_dir_all(&config.data_dir).unwrap();
        // Nothing listens on port 1.
        config.bootnodes =
            vec![format!("/ip4/127.0.0.1/tcp/1/p2p/{}", swanomaly_p2p::PeerId::random()).parse().unwrap()];
        let (handle, dials) = start_p2p(&config, 1).await.unwrap();
        assert!(dials);
        let mut handle = handle.unwrap();
        loop {
            let event = tokio::time::timeout(Duration::from_secs(30), handle.events.recv()).await.unwrap().unwrap();
            if matches!(event, swanomaly_p2p::Event::Connected(p) if p == seed.peer_id) {
                break;
            }
        }
    }

    /// A node started with neither --p2p nor --bootnode asks the DNS seeds, and counts them as peers to reach even while no name
    /// resolves: it is not a node that may mine on its own.
    #[tokio::test]
    async fn a_node_with_no_p2p_and_no_bootnode_reaches_for_the_seeds() {
        for seed in ["localhost", "no-such-seed.test"] {
            let dir = tempfile::tempdir().unwrap();
            let (handle, dials) = start_p2p(&lone_config(dir.path(), seed), 1).await.unwrap();
            assert!(handle.is_some() && dials, "{seed}");
        }
    }
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    /// Calls for a new address arrive every 2 ms: the budget still gives one build every 3 s. Counted in whole milliseconds divided by
    /// 3,000, such calls earned nothing and no miner got a new template.
    #[test]
    fn the_template_budget_fills_however_often_it_is_asked() {
        let start = Instant::now();
        let mut budget = TemplateBudget::new(1, Duration::from_secs(3), start);
        let built = (0..4_500u32).filter(|i| budget.take(start + Duration::from_millis(2) * *i)).count();
        // The burst, then the builds earned at 3 s and at 6 s (the last call is at 8.998 s).
        assert_eq!(built, 3);
    }

    /// A peer that asks more often than once a millisecond earns its 40 units a second all the same.
    #[test]
    fn a_peer_budget_fills_however_often_the_peer_asks() {
        let start = Instant::now();
        let peer = swanomaly_p2p::PeerId::random();
        let mut budgets = PeerBudgets::default();
        let mut served = 0;
        for i in 0..11_112u32 {
            let answer = budgets.admit(peer, 5, start + Duration::from_micros(900) * i);
            assert_ne!(answer, Admission::Ban, "call {i}");
            served += u32::from(answer == Admission::Serve);
        }
        // 200 units of burst and 399.996 earned by the last call, at 5 units a request.
        assert_eq!(served, 119);
    }

    /// A node that is refused asks again every `BODY_RETRY` with all its batches in flight. The peer that serves it must never ban it for
    /// that, and must serve it at the rate its budget gives: the retry costs at most one batch of requests every few seconds.
    #[test]
    fn a_node_that_asks_again_after_a_refusal_is_never_banned() {
        let start = Instant::now();
        let peer = swanomaly_p2p::PeerId::random();
        let mut budgets = PeerBudgets::default();
        let cost = request_cost(&SyncRequest::BlocksByHash { hashes: vec![Hash::default(); BODY_BATCH] });
        let cycles = 10_000u32;
        let mut served = 0u64;
        for i in 0..cycles {
            let now = start + BODY_RETRY * i;
            for _ in 0..BODY_BATCHES_IN_FLIGHT {
                let answer = budgets.admit(peer, cost, now);
                assert_ne!(answer, Admission::Ban, "cycle {i}");
                served += u64::from(answer == Admission::Serve);
            }
        }
        // The burst and everything earned, to within one batch.
        let earned = PEER_BURST + PEER_REFILL * BODY_RETRY.as_secs() * u64::from(cycles - 1);
        assert!(served * cost + cost > earned, "served {served} batches of {cost} units, {earned} units were offered");
    }

    fn budgets(now: Instant) -> TemplateBudgets {
        // Small figures of their own, so that what one caller may take of another's is seen in a short run.
        TemplateBudgets::new(TemplateBudget::new(20, Duration::from_secs(3), now), (5, Duration::from_secs(12)))
    }

    /// The budgets a node starts with.
    fn production(now: Instant) -> TemplateBudgets {
        TemplateBudgets::new(
            TemplateBudget::new(TEMPLATE_BUILD_BURST, TEMPLATE_BUILD_EVERY, now),
            (CLIENT_BUILD_BURST, CLIENT_BUILD_EVERY),
        )
    }

    /// The template cache stays within its count and its bytes, dropping the oldest first.
    #[test]
    fn the_oldest_templates_leave_the_cache_first() {
        let entries = [(1u8, 30u32, 40usize), (2, 10, 40), (3, 20, 40)];
        assert_eq!(oldest_to_drop(&entries, 40, 10, 160), Vec::<u8>::new());
        assert_eq!(oldest_to_drop(&entries, 40, 10, 150), vec![2]);
        assert_eq!(oldest_to_drop(&entries, 40, 10, 100), vec![2, 3]);
        assert_eq!(oldest_to_drop(&entries, 40, 3, 1_000), vec![2]);
        assert_eq!(oldest_to_drop(&entries, 500, 10, 100), vec![2, 3, 1]);
    }

    /// Two hundred miners on one public node, each from its own address, asking every 30 s; 5 ms a build.
    #[test]
    fn a_public_node_serves_many_remote_miners() {
        let start = Instant::now();
        let mut budgets = production(start);
        let mut refused = 0;
        // Twenty rounds of 30 s; in each, the miners ask one after the other over a tenth of a second (a new tip reaches them all at once).
        for round in 0..20u32 {
            for miner in 0..200u32 {
                let now = start + Duration::from_secs(30) * round + Duration::from_micros(500) * miner;
                let client = Some(IpAddr::from([10, 0, (miner >> 8) as u8, miner as u8]));
                match budgets.draw(client, false, false, now) {
                    Some(drawn) => budgets.charge(drawn, client, Duration::from_millis(5)),
                    None => refused += 1,
                }
            }
        }
        assert_eq!(refused, 0);
    }

    /// Five hundred miners whose work changes every 5 s (pool shares): the refreshes stop at half the saved budget, so a new tip is served.
    #[test]
    fn refreshes_leave_what_a_new_tip_needs() {
        let start = Instant::now();
        let mut budgets = production(start);
        let mut draw = |miner: u32, holds_work: bool, now: Instant| {
            let client = Some(IpAddr::from([10, 2, (miner >> 8) as u8, miner as u8]));
            let drawn = budgets.draw(client, false, holds_work, now);
            if let Some(drawn) = drawn {
                budgets.charge(drawn, client, Duration::from_millis(5));
            }
            drawn.is_some()
        };
        for miner in 0..500 {
            assert!(draw(miner, false, start));
        }
        // Two minutes of a refresh every 5 s each: 100 builds a second asked, 50 paid for at this cost.
        for i in 0..14_400u32 {
            draw(i % 500, true, start + Duration::from_millis(1_000) + Duration::from_micros(8_333) * i);
        }
        let tip = start + Duration::from_secs(122);
        assert_eq!((0..500).filter(|m| !draw(*m, false, tip)).count(), 0, "every miner gets work on the new tip");
    }

    /// `addresses` addresses asking for new miners `rate` times a second in all, for two minutes; in the second minute a new miner every two
    /// seconds, each at its own address. Returns how many of those miners were served, of how many.
    fn new_miners_under_flood(addresses: u32, rate: u32) -> (u32, u32) {
        let start = Instant::now();
        let mut budgets = production(start);
        let (mut served, mut asked) = (0, 0);
        for i in 0..rate * 120 {
            let now = start + Duration::from_secs(1) / rate * i;
            let [_, _, hi, lo] = (i % addresses).to_be_bytes();
            let flooder = Some(IpAddr::from([198, 51, hi, lo]));
            if let Some(drawn) = budgets.draw(flooder, false, false, now) {
                budgets.charge(drawn, flooder, Duration::from_micros(200));
            }
            if i >= rate * 60 && i % (rate * 2) == rate {
                let honest = Some(IpAddr::from([203, 0, (i / (rate * 2)) as u8, 2]));
                asked += 1;
                served += u32::from(budgets.draw(honest, false, false, now + Duration::from_micros(10)).is_some());
            }
        }
        (served, asked)
    }

    /// Once their saved parts are used the addresses of a flood are held to their refill, and a miner that arrives gets work. With parts so
    /// large that the node budget never lets them be used up, it got none; with a node budget close to the sum of the refills, it gets none
    /// while the parts last.
    #[test]
    fn forty_addresses_do_not_take_the_work_of_new_miners() {
        assert_eq!(new_miners_under_flood(40, 400), (30, 30));
    }

    #[test]
    fn five_hundred_addresses_do_not_take_the_work_of_new_miners() {
        assert_eq!(new_miners_under_flood(500, 1_000), (30, 30));
    }

    /// A rig farm, a campus or a VPN exit: many miner addresses behind one network address. Its refreshes leave its part alone, and a
    /// miner of it that has no work yet gets some from the part or from what the node can spare.
    #[test]
    fn many_miners_behind_one_address_get_work_for_a_new_tip() {
        let start = Instant::now();
        let mut budgets = production(start);
        let farm = Some(IpAddr::from([203, 0, 113, 77]));
        let mut draw = |holds_work: bool, now: Instant| {
            let drawn = budgets.draw(farm, false, holds_work, now);
            if let Some(drawn) = drawn {
                budgets.charge(drawn, farm, Duration::from_millis(1));
            }
            drawn.is_some()
        };
        assert_eq!((0..300).filter(|_| !draw(false, start)).count(), 0);
        // 300 miners refreshed every 5 s for two minutes, then a new tip.
        for i in 0..7_200u32 {
            draw(true, start + Duration::from_secs(1) + Duration::from_micros(16_666) * i);
        }
        let tip = start + Duration::from_secs(122);
        assert_eq!((0..300).filter(|_| !draw(false, tip)).count(), 0);
    }

    /// The refreshes of an address leave its part alone: when others have then drawn the node below half, a new miner of that address
    /// is still served.
    #[test]
    fn a_refresh_leaves_the_part_of_its_address_alone() {
        let start = Instant::now();
        let mut budgets = production(start);
        let farm = Some(IpAddr::from([203, 0, 113, 77]));
        for _ in 0..100 {
            assert!(budgets.draw(farm, false, true, start).is_some());
        }
        // Other addresses use their whole parts, half the saved budget in all: what is left is under half, and not nothing.
        for i in 0..TEMPLATE_BUILD_BURST / 2 {
            let other = Some(IpAddr::from([198, 51, (i / 20) as u8, 1]));
            budgets.draw(other, false, false, start);
        }
        assert!(budgets.draw(farm, false, true, start).is_none(), "the node is below half");
        assert!(budgets.draw(farm, false, false, start).is_some());
    }

    /// Slow builds are counted as slow: however many are asked for, they hold the lock at most a quarter of the time.
    #[test]
    fn slow_builds_hold_the_lock_at_most_a_quarter_of_the_time() {
        let start = Instant::now();
        let mut budgets = production(start);
        let mut held = Duration::ZERO;
        for i in 0..6_000u32 {
            let now = start + Duration::from_millis(100) * i;
            let client = Some(IpAddr::from([10, 1, (i % 50) as u8, 1]));
            if let Some(drawn) = budgets.draw(client, false, false, now) {
                budgets.charge(drawn, client, Duration::from_secs(1));
                held += Duration::from_secs(1);
            }
        }
        // Ten minutes: a quarter is 150 s, plus what the saved burst (20 s of credit) pays for and the build that spends the last unit.
        assert!((Duration::from_secs(150)..=Duration::from_secs(166)).contains(&held), "{held:?}");
    }

    /// Callers with addresses that never did any work spend the common budget; a miner with a share is still served.
    #[test]
    fn a_miner_that_did_work_is_served_under_a_flood_of_addresses() {
        let start = Instant::now();
        let mut budgets = production(start);
        let honest = Some(IpAddr::from([203, 0, 113, 2]));
        let (mut served, mut asked) = (0, 0);
        // Forty addresses, 400 requests a second in all, for a minute; the honest miner asks every 5 s.
        for i in 0..24_000u32 {
            let now = start + Duration::from_micros(2_500) * i;
            let flooder = Some(IpAddr::from([198, 51, 100, (i % 40) as u8]));
            if let Some(drawn) = budgets.draw(flooder, false, false, now) {
                budgets.charge(drawn, flooder, Duration::from_millis(5));
            }
            if i % 2_000 == 1_999 {
                asked += 1;
                if let Some(drawn) = budgets.draw(honest, true, false, now) {
                    budgets.charge(drawn, honest, Duration::from_millis(5));
                    served += 1;
                }
            }
        }
        assert_eq!((served, asked), (12, 12));
    }

    /// One address asking ten times a second for ten minutes leaves the builds of a miner who asks every 30 s alone.
    #[test]
    fn one_client_cannot_take_the_builds_of_the_others() {
        let start = Instant::now();
        let mut budgets = budgets(start);
        let (attacker, honest) = (Some(IpAddr::from([203, 0, 113, 1])), Some(IpAddr::from([203, 0, 113, 2])));
        let (mut attacker_served, mut honest_served) = (0, 0);
        for i in 0..6_000u32 {
            let now = start + Duration::from_millis(100) * i;
            attacker_served += u32::from(budgets.take(attacker, now));
            if i % 300 == 299 {
                honest_served += u32::from(budgets.take(honest, now));
            }
        }
        assert_eq!(honest_served, 20, "every request of the honest miner is served");
        // The node earns 219 builds by the last call (its burst and one every 3 s). The attacker has them all but the miner's 20 and the
        // 8 still saved: its own part and whatever the node can spare.
        assert_eq!(attacker_served, 191);
        let now = start + Duration::from_secs(600);
        assert_eq!(
            (0..5).filter(|_| budgets.take(honest, now)).count(),
            4,
            "the rest of the miner's own burst (it used one at 599.9 s)"
        );
    }

    /// A client alone is served as fast as the node earns builds: one every 5 s for ten minutes, faster than its own part.
    #[test]
    fn a_client_alone_is_not_held_to_its_part() {
        let start = Instant::now();
        let mut budgets = budgets(start);
        let pool = Some(IpAddr::from([10, 90, 0, 7]));
        assert_eq!((0..120u32).filter(|i| budgets.take(pool, start + Duration::from_secs(5) * *i)).count(), 120);
    }

    /// Every address of one IPv6 /64 is one client, and an IPv4 address written as IPv6 is its IPv4 self.
    #[test]
    fn the_addresses_of_one_ipv6_64_share_one_part() {
        let start = Instant::now();
        let mut budgets = budgets(start);
        let served = (0..1_000u16)
            .filter(|i| budgets.take(Some(IpAddr::from([0x2001, 0xdb8, 0, 1, 0, 0, 0, *i])), start))
            .count();
        // One part of 5, and the 5 the node can spare.
        assert_eq!(served, 10);
        assert!(
            budgets.take(Some(IpAddr::from([0x2001, 0xdb8, 0, 2, 0, 0, 0, 1])), start),
            "the next /64 is another client"
        );
        assert_eq!(build_client("::ffff:203.0.113.9".parse().unwrap()), Some(IpAddr::from([203, 0, 113, 9])));
    }

    /// A caller on this machine has the whole budget of the node, and a refusal by the node costs a client none of its part.
    #[test]
    fn a_local_caller_has_no_part_and_a_refusal_costs_nothing() {
        let start = Instant::now();
        let mut budgets = budgets(start);
        let client = Some(IpAddr::from([203, 0, 113, 3]));
        let local = (0..30).filter(|_| budgets.take(Some(IpAddr::from([127, 0, 0, 1])), start)).count();
        assert_eq!(local, 20, "the burst of the node");
        assert!((0..100).all(|_| !budgets.take(client, start)), "the node has nothing left");
        let later = start + Duration::from_secs(15);
        assert_eq!(
            (0..100).filter(|_| budgets.take(client, later)).count(),
            5,
            "the node earned 5, and the part is untouched"
        );
    }
}

/// After a stall one round holds shares of several difficulties (ADR 0151): the builder lists only those of its own block's difficulty,
/// or every node would refuse the block.
#[cfg(all(test, feature = "devnet"))]
mod share_list_tests {
    use super::*;

    #[test]
    fn a_template_lists_only_the_shares_of_its_own_difficulty() {
        let dir = tempfile::tempdir().unwrap();
        let keys = DevnetKeys::derive().unwrap();
        let g = swanomaly_state::genesis::build(&keys.genesis_config().unwrap()).unwrap();
        let mut node = Node::open(dir.path(), Some(&g)).unwrap();
        let template = node.template(keys.miner_address(), now()).unwrap().template;
        // The filter reads the template fields alone: these two need no winning ticket.
        let good = ShareLeaf { template: template.clone(), nonce: [1; 32], trace_digest: [2; 32], ticket: [3; 32] };
        let mut stale = ShareLeaf { nonce: [4; 32], ticket: [5; 32], ..good.clone() };
        stale.template.difficulty_bits += 65_536;
        node.shares.rounds.insert((template.height, template.prev_hash), vec![good.clone(), stale]);
        assert_eq!(node.current_shares(template.timestamp).unwrap(), vec![good]);
    }

    #[test]
    fn a_full_round_keeps_the_lowest_tickets_whenever_they_arrive() {
        let dir = tempfile::tempdir().unwrap();
        let keys = DevnetKeys::derive().unwrap();
        let g = swanomaly_state::genesis::build(&keys.genesis_config().unwrap()).unwrap();
        let mut node = Node::open(dir.path(), Some(&g)).unwrap();
        let template = node.template(keys.miner_address(), now()).unwrap().template;
        // Keeping a share reads the leaf and the round alone: the replay happens before.
        let leaf = |i: u32, high: u8| {
            let mut ticket = [high; 32];
            ticket[28..].copy_from_slice(&i.to_be_bytes());
            let mut nonce = [0; 32];
            nonce[..4].copy_from_slice(&i.to_be_bytes());
            ShareLeaf { template: template.clone(), nonce, trace_digest: [2; 32], ticket }
        };
        let round = node.round_of_share(&leaf(0, 9)).unwrap();
        let cap = u32::try_from(SHARE_POOL_ROUND_CAP).unwrap();
        for i in 0..cap {
            assert!(matches!(node.keep_share(&round, leaf(i, 9)), ShareStatus::Kept { .. }));
        }
        let worse = leaf(cap, 10);
        assert_eq!(node.share_settled(&round, &worse), Some(ShareStatus::RoundFull));
        assert_eq!(node.keep_share(&round, worse), ShareStatus::RoundFull);
        let better = leaf(cap + 1, 1);
        assert_eq!(node.share_settled(&round, &better), None);
        assert!(matches!(node.keep_share(&round, better.clone()), ShareStatus::Kept { .. }));
        assert_eq!(node.open_round_pool(), SHARE_POOL_ROUND_CAP);
        assert!(node.current_shares(template.timestamp).unwrap().contains(&better));
        assert_eq!(
            node.share_settled(&round, &leaf(cap - 1, 9)),
            Some(ShareStatus::Duplicate),
            "the one that left stays known"
        );
    }
}
