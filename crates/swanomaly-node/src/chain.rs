//! Chain selection (§6.9, §6.10, §6.18).
//!
//! The node keeps every valid header it has seen with its cumulative work, connects blocks on
//! top of the tip after the full validity checks of §6.10, and switches to a side branch only
//! when its cumulative work is strictly greater (ties go to the first seen). A switch disconnects
//! blocks back to the fork point with their undo records, then validates and connects the
//! branch; if a branch block is invalid the original chain is restored. Reorganisations deeper
//! than 720 blocks need operator confirmation (§6.9) and are refused here with an alert.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ruint::aliases::U256;

use swanomaly_consensus::difficulty::work;
use swanomaly_consensus::lottery::{ticket, ticket_wins_block};
use swanomaly_primitives::block::{Block, BlockHeader};
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::hash::encode;
/// Blocks below the tip over which a balance history is read: twice the deep-reorganisation guard, which is as far back as the pool and the
/// treasury ask (review 2026-12-19, H4).
const BALANCE_WINDOW: u64 = 2 * DEEP_REORG_GUARD;

use swanomaly_primitives::params::{BEACON_DEPTH, DEEP_REORG_GUARD, HELDOUT_LAG_BLOCKS, MTP_WINDOW};
use swanomaly_state::genesis::Genesis;
use swanomaly_state::replay::AttemptReplay;
use swanomaly_state::train::ModelTrainer;
use swanomaly_state::transition::{self, Assembled, ChainView, TemplateRequest};
use swanomaly_state::{BlockError, ChangeSet, Overlay, StateError, StateKey, Store, TxError};

use crate::db::{ChainDb, ChainStore, DbError};

/// Orphans kept while waiting for their parent: at most this many (review F3) ...
const MAX_ORPHANS: usize = 256;
/// ... at most this many bytes of blocks (the oldest go first) ...
const MAX_ORPHAN_BYTES: usize = 32 * 1024 * 1024;
/// ... and for at most this long (node clock, seconds): a missing parent that has not come in ten minutes is not coming.
const ORPHAN_TTL_SECS: u64 = 600;
/// Blocks kept off the best chain (side branches and the blocks a reorganisation disconnected): at most this many, and this many bytes.
/// The lowest heights are removed first. A partition longer than this is not followed without a fresh sync.
const MAX_SIDE_BLOCKS: usize = 4096;
const MAX_SIDE_BYTES: usize = 256 * 1024 * 1024;
/// Fork-point states kept in memory (each is the undo of the blocks above the fork point, read once per tip).
const MAX_FORK_STATES: usize = 8;
/// Scratch states of side-branch blocks kept in memory (each is a whole copy of the state; see `scratch_state`).
const MAX_SCRATCH_STATES: usize = 4;
/// Side blocks executed on a scratch copy to reach the state of a side parent; a longer side branch is not checked early.
const MAX_SCRATCH_FORWARD: usize = 8;
/// Blocks of undo records read from the tip to reach the state of a best-chain parent on a scratch copy; a deeper fork point is not checked
/// early. Twice the reorganisation guard, as for the balance history.
const MAX_SCRATCH_REVERT: u64 = 2 * DEEP_REORG_GUARD;
/// Hashes of blocks the scratch check refused, so that sending one again costs no second execution. Oldest out first.
const MAX_REFUSED: usize = 1024;

/// Chain failures.
#[derive(Debug, thiserror::Error)]
pub enum ChainError {
    /// The block breaks a consensus rule.
    #[error("invalid block: {0}")]
    Invalid(#[from] BlockError),
    /// The block descends from a block already found invalid.
    #[error("block descends from an invalid block")]
    InvalidAncestor,
    /// Switching would disconnect more than 720 blocks; an operator must confirm (§6.9).
    #[error("reorganisation of {depth} blocks needs operator confirmation")]
    DeepReorg {
        /// Blocks that would be disconnected.
        depth: u64,
    },
    /// No refused reorganisation matches the confirmation.
    #[error("no pending reorganisation to that block")]
    NoPendingReorg,
    /// The database belongs to another genesis.
    #[error("database genesis differs from the configured genesis")]
    GenesisMismatch,
    /// The database is empty and no genesis was provided.
    #[error("database not initialised; run `swanomaly-node init` first")]
    NotInitialised,
    /// Rebuilt state does not match the tip's `state_root`.
    #[error("stored state does not match the tip state root")]
    StateMismatch,
    /// Database failure.
    #[error("database: {0}")]
    Db(#[from] DbError),
    /// State failure.
    #[error("state: {0}")]
    State(#[from] StateError),
    /// This build does not match the table registry (ADR 0167): the node stopped connecting blocks so that it cannot split the chain.
    #[error("this build does not match the table registry: {0}")]
    BuildMismatch(String),
}

/// What happened to a submitted block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accepted {
    /// Connected on top of the previous tip.
    Extended {
        /// New tip.
        hash: Hash,
        /// Its height.
        height: u64,
    },
    /// The chain switched to a heavier branch.
    Reorganised {
        /// New tip.
        hash: Hash,
        /// Its height.
        height: u64,
        /// Blocks disconnected from the old chain, newest first.
        disconnected: Vec<Block>,
    },
    /// Stored on a lighter side branch.
    SideChain {
        /// Block hash.
        hash: Hash,
    },
    /// Already known.
    AlreadyKnown,
    /// Parent unknown; kept until it arrives.
    Orphan {
        /// The missing parent.
        parent: Hash,
    },
}

/// A block waiting for its parent.
#[derive(Debug, Clone)]
struct OrphanEntry {
    hash: Hash,
    parent: Hash,
    block: Block,
    bytes: usize,
    at: u64,
}

/// A block kept off the best chain.
#[derive(Debug, Clone, Copy)]
struct SideInfo {
    height: u64,
    prev: Hash,
    bytes: usize,
}

#[derive(Debug, Clone)]
struct Meta {
    header: BlockHeader,
    total_work: U256,
    invalid: bool,
}

/// The node's view of the chain: database, state at the tip and the header tree.
pub struct Chain<S: ChainStore = ChainDb> {
    db: S,
    store: Store,
    network_id: u32,
    genesis_hash: Hash,
    metas: BTreeMap<Hash, Meta>,
    /// Best chain: hash by height.
    best: Vec<Hash>,
    /// Blocks whose parent is unknown, oldest first; each has passed the public proof (review F3).
    orphans: VecDeque<OrphanEntry>,
    orphan_bytes: usize,
    orphan_limits: (usize, usize),
    /// Blocks off the best chain, with the bytes they take on disk.
    side: BTreeMap<Hash, SideInfo>,
    side_bytes: usize,
    side_limits: (usize, usize),
    /// State of a fork point on the best chain, as the writes that turn the tip state into it, by fork-point hash; valid for `fork_states_tip`.
    fork_states: BTreeMap<Hash, BTreeMap<StateKey, Option<Vec<u8>>>>,
    fork_states_tip: Hash,
    /// State after a block of a side branch (or of a best-chain block deeper than the guard), as a whole scratch copy, by block hash: it
    /// depends only on the blocks up to that block, so a change of the tip does not invalidate it. At most `MAX_SCRATCH_STATES`, oldest out first.
    scratch: BTreeMap<Hash, std::sync::Arc<Store>>,
    scratch_order: VecDeque<Hash>,
    /// Side blocks the scratch check refused (see `MAX_REFUSED`), and the order they came in.
    refused: BTreeSet<Hash>,
    refused_order: VecDeque<Hash>,
    /// Tests only: switches the scratch check of side blocks off, to exercise what happens when it skips a block (a pruned node, a long branch).
    #[cfg(test)]
    scratch_check: bool,
    /// A heavier branch refused by the 720-block guard, waiting for the operator (§6.9).
    pending_reorg: Option<(Hash, u64)>,
    /// Deepest reorganisation accepted without the operator (policy, A.3; 720 by default).
    reorg_guard: u64,
    /// How many blocks below the tip `balance_after` reads (review 2026-12-19, H4).
    balance_window: u64,
    /// Replays the winning attempt of every block and every paid share (ADR 0139).
    replay: std::sync::Arc<dyn AttemptReplay>,
    /// Trains the model of the drawn table in every block (ADR 0142).
    trainer: std::sync::Arc<dyn ModelTrainer>,
    /// First height at which the stall relief applies (ADR 0151); `STALL_RELIEF_ACTIVATION_HEIGHT` unless a test changes it.
    stall_relief_from: u64,
    /// Factor applied to the waiting time the stall relief counts (ADR 0165).
    stall_relief_scale: u64,
    /// First height of the open lottery; `Network::open_lottery_from` unless a test changes it.
    open_lottery_from: u64,
    /// ASERT half-life of the network, in seconds (ADR 0153).
    asert_half_life: i64,
    /// First height at which the unlocked vesting founder coins move to `DEV_FUND` (ADR 0158).
    founder_release_from: u64,
}

/// Whether a refusal of the scratch execution of a side block is a verdict the connection would reach too: a function of the block and the state of
/// its parent alone. The time rules (a clock), a missing engine for a share, the trainer, the storage and the encoding are not: they are left to
/// the connection.
fn scratch_verdict_is_final(e: &BlockError) -> bool {
    match e {
        BlockError::Transaction { error, .. } => !matches!(error, TxError::State(_)),
        BlockError::Header(_) | BlockError::StateRoot => true,
        BlockError::Shares(why) => *why != "share replay",
        _ => false,
    }
}

/// The ASERT half-life (seconds) and the first height of the stall relief of the network with this chain id (ADR 0151, ADR 0153): 1,200 s and
/// height 1 on the mainnet, 3,600 s and height 1,618 on the testnet and the devnet; an unknown chain id reads the testnet's.
#[must_use]
pub fn network_difficulty_rules(chain_id: u32) -> (i64, u64, u64, u64) {
    use swanomaly_primitives::address::Network;
    let network = Network::from_chain_id(chain_id).unwrap_or(Network::Testnet);
    (
        network.asert_half_life(),
        network.stall_relief_from(),
        network.founder_release_from(),
        network.stall_relief_scale(),
    )
}

/// The state at start-up (ADR 0031): over the persisted tree when the database has one whose
/// root is the tip's `state_root`; otherwise the tree is built from the values once and written,
/// so the next start reads it from disk.
fn load_store<S: ChainStore>(db: &mut S, state_root: &Hash) -> Result<Store, ChainError> {
    if let Some((backing, version)) = db.tree()? {
        if let Ok(store) = Store::from_persisted(db.state()?, backing, version, state_root) {
            return Ok(store);
        }
        tracing::warn!("persisted state tree does not match the tip; rebuilding it");
    }
    let mut store = Store::from_values(db.state()?)?;
    if store.root() != *state_root {
        return Err(ChainError::StateMismatch);
    }
    if let Some(update) = store.last_update() {
        db.write_tree(update)?;
        if let Some((backing, _)) = db.tree()? {
            store.attach(backing);
        }
    }
    Ok(store)
}

/// The engines a chain replays with: the reference simulators, or the stand-in of the unit tests.
fn default_replay() -> std::sync::Arc<dyn AttemptReplay> {
    #[cfg(test)]
    {
        std::sync::Arc::new(crate::replay::TestReplay)
    }
    #[cfg(not(test))]
    {
        std::sync::Arc::new(crate::replay::MemoReplay::new(crate::replay::ReferenceReplay))
    }
}

/// The trainer a chain uses: the integer model of the eight AI tables, or the stand-in of the unit tests.
fn default_trainer() -> std::sync::Arc<dyn ModelTrainer> {
    #[cfg(test)]
    {
        std::sync::Arc::new(swanomaly_state::train::StandInTrainer)
    }
    #[cfg(not(test))]
    {
        std::sync::Arc::new(crate::train::MemoTrainer::new(crate::train::ReferenceTrainer))
    }
}

impl<S: ChainStore> Chain<S> {
    /// Opens the chain. An empty database is initialised from `genesis`; a populated one must
    /// match it when given.
    pub fn open(mut db: S, genesis: Option<&Genesis>) -> Result<Chain<S>, ChainError> {
        match (db.genesis()?, genesis) {
            (None, None) => return Err(ChainError::NotInitialised),
            (None, Some(g)) => {
                let changes =
                    ChangeSet { writes: g.store.entries().map(|(k, v)| (k.clone(), Some(v.clone()))).collect() };
                db.init_genesis(&g.hash, &g.block, &changes)?;
            }
            (Some(stored), Some(g)) if stored != g.hash => return Err(ChainError::GenesisMismatch),
            _ => {}
        }
        let genesis_hash = db.genesis()?.ok_or(ChainError::NotInitialised)?;
        let tip = db.tip()?.ok_or(ChainError::NotInitialised)?;

        // Header tree with cumulative work, in height order so parents come first.
        let mut headers = db.headers()?;
        headers.sort_by_key(|(_, h)| h.height);
        let mut metas: BTreeMap<Hash, Meta> = BTreeMap::new();
        for (hash, header) in headers {
            let parent_work =
                if header.height == 0 { Some(U256::ZERO) } else { metas.get(&header.prev_hash).map(|m| m.total_work) };
            if let Some(pw) = parent_work {
                let total_work = pw.saturating_add(work(header.difficulty_bits));
                metas.insert(hash, Meta { header, total_work, invalid: false });
            }
        }
        let tip_header = metas.get(&tip).map(|m| m.header.clone()).ok_or(ChainError::NotInitialised)?;
        let mut best = Vec::with_capacity(usize::try_from(tip_header.height).unwrap_or(0) + 1);
        let mut cur = tip;
        loop {
            best.push(cur);
            let Some(m) = metas.get(&cur) else { return Err(ChainError::NotInitialised) };
            if m.header.height == 0 {
                break;
            }
            cur = m.header.prev_hash;
        }
        best.reverse();

        let on_best: BTreeSet<Hash> = best.iter().copied().collect();
        // The size of each side block is read back, so that the byte limit of the side blocks holds after a restart as before it (review 2026-12-19,
        // L4: they were counted as 0 bytes and the limit started over at every start).
        let mut side: BTreeMap<Hash, SideInfo> = BTreeMap::new();
        let mut side_bytes = 0usize;
        for (h, m) in metas.iter().filter(|(h, _)| !on_best.contains(*h)) {
            let bytes = db.block(h)?.and_then(|b| encode(&b).ok()).map_or(0, |b| b.len());
            side_bytes = side_bytes.saturating_add(bytes);
            side.insert(*h, SideInfo { height: m.header.height, prev: m.header.prev_hash, bytes });
        }
        let store = load_store(&mut db, &tip_header.state_root)?;
        let chain_id = tip_header.chain_id;
        let (asert_half_life, stall_relief_from, founder_release_from, stall_relief_scale) =
            network_difficulty_rules(chain_id);
        Ok(Chain {
            db,
            store,
            network_id: chain_id,
            genesis_hash,
            metas,
            best,
            orphans: VecDeque::new(),
            orphan_bytes: 0,
            orphan_limits: (MAX_ORPHANS, MAX_ORPHAN_BYTES),
            side,
            side_bytes,
            side_limits: (MAX_SIDE_BLOCKS, MAX_SIDE_BYTES),
            fork_states: BTreeMap::new(),
            fork_states_tip: tip,
            scratch: BTreeMap::new(),
            scratch_order: VecDeque::new(),
            refused: BTreeSet::new(),
            refused_order: VecDeque::new(),
            #[cfg(test)]
            scratch_check: true,
            pending_reorg: None,
            reorg_guard: DEEP_REORG_GUARD,
            balance_window: BALANCE_WINDOW,
            replay: default_replay(),
            trainer: default_trainer(),
            stall_relief_from,
            stall_relief_scale,
            open_lottery_from: swanomaly_primitives::address::Network::from_chain_id(chain_id)
                .map_or(u64::MAX, swanomaly_primitives::address::Network::open_lottery_from),
            asert_half_life,
            founder_release_from,
        })
    }

    /// Orphans waiting for their parent.
    #[must_use]
    pub fn orphan_count(&self) -> usize {
        self.orphans.len()
    }

    /// Bytes of the orphans waiting for their parent.
    #[must_use]
    pub fn orphan_bytes(&self) -> usize {
        self.orphan_bytes
    }

    /// Blocks kept off the best chain.
    #[must_use]
    pub fn side_count(&self) -> usize {
        self.side.len()
    }

    /// Bytes of the blocks kept off the best chain.
    #[must_use]
    pub fn side_bytes(&self) -> usize {
        self.side_bytes
    }

    /// Sets the orphan limits, count and bytes (tests and tools only).
    pub fn set_orphan_limits(&mut self, count: usize, bytes: usize) {
        self.orphan_limits = (count, bytes);
    }

    /// Sets the limits of the blocks kept off the best chain, count and bytes (tests and tools only).
    pub fn set_side_limits(&mut self, count: usize, bytes: usize) {
        self.side_limits = (count, bytes);
    }

    /// Switches the scratch check of side blocks on or off (tests only: with it off the chain behaves as before it existed).
    #[cfg(test)]
    pub fn set_scratch_check(&mut self, on: bool) {
        self.scratch_check = on;
        if !on {
            self.refused.clear();
            self.refused_order.clear();
        }
    }

    /// Scratch states of side blocks kept in memory (tests and tools only).
    #[must_use]
    pub fn scratch_states(&self) -> usize {
        self.scratch.len()
    }

    /// Chain id.
    #[must_use]
    pub fn chain_id(&self) -> u32 {
        self.network_id
    }

    /// Genesis hash.
    #[must_use]
    pub fn genesis_hash(&self) -> Hash {
        self.genesis_hash
    }

    /// Tip hash.
    #[must_use]
    pub fn tip_hash(&self) -> Hash {
        self.best.last().copied().unwrap_or(self.genesis_hash)
    }

    /// Tip header.
    #[must_use]
    pub fn tip(&self) -> &BlockHeader {
        &self.metas[&self.tip_hash()].header
    }

    /// Tip height.
    #[must_use]
    pub fn height(&self) -> u64 {
        self.tip().height
    }

    /// Cumulative work of the tip.
    #[must_use]
    pub fn tip_work(&self) -> U256 {
        self.metas[&self.tip_hash()].total_work
    }

    /// State at the tip.
    #[must_use]
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The underlying storage (pruning by the embedding program).
    pub fn storage_mut(&mut self) -> &mut S {
        &mut self.db
    }

    /// Drops state-tree versions older than the last `keep` commits (pruned mode, §6.18). Undo
    /// records still roll back past that point: the tree is then rebuilt from the values.
    pub fn prune_state(&mut self, keep: u64) {
        if let Some(v) = self.store.version()
            && v > keep
        {
            self.store.prune(v - keep);
            if let Err(e) = self.db.prune_tree(v - keep) {
                tracing::warn!(error = %e, "persisted tree not pruned");
            }
        }
    }

    /// Best-chain hash at a height.
    #[must_use]
    pub fn hash_at(&self, height: u64) -> Option<Hash> {
        usize::try_from(height).ok().and_then(|h| self.best.get(h)).copied()
    }

    /// A known header.
    #[must_use]
    pub fn header(&self, hash: &Hash) -> Option<&BlockHeader> {
        self.metas.get(hash).map(|m| &m.header)
    }

    /// Balance of `address` after the best-chain block at `height` (§13.6: the treasury measures
    /// an account's inflow from it). Read from the undo record of the first later block
    /// that wrote the account, or from the tip state; `None` above the tip or once the undo
    /// records needed were pruned (§6.18).
    pub fn balance_after(
        &self,
        address: &swanomaly_primitives::Address,
        height: u64,
    ) -> Result<Option<u64>, ChainError> {
        let key = swanomaly_state::StateKey::account(address);
        let Some(value) = self.value_after(&key, height)? else { return Ok(None) };
        Ok(Some(match value {
            Some(bytes) => {
                borsh::from_slice::<swanomaly_primitives::state::Account>(&bytes)
                    .map_err(|_| DbError::Corrupt("undo account"))?
                    .balance
            }
            None => 0,
        }))
    }

    /// The bytes of state entry `key` after the best-chain block at `height` (`Some(None)`: the entry did not exist), read from the
    /// undo record of the first later block that wrote it, or from the tip state. `None` above the tip, further back than the node
    /// reads, or once an undo record needed was pruned (§6.18).
    pub fn value_after(
        &self,
        key: &swanomaly_state::StateKey,
        height: u64,
    ) -> Result<Option<Option<Vec<u8>>>, ChainError> {
        if height > self.height() || self.height() - height > self.balance_window {
            return Ok(None);
        }
        for h in height + 1..=self.height() {
            let Some(hash) = self.hash_at(h) else { return Ok(None) };
            let Some(undo) = self.db.undo(&hash)? else { return Ok(None) };
            if let Some((_, previous)) = undo.previous.iter().find(|(k, _)| k == key) {
                return Ok(Some(previous.clone()));
            }
        }
        Ok(Some(self.store.get_raw(key).map(<[u8]>::to_vec)))
    }

    /// A stored block.
    pub fn block(&self, hash: &Hash) -> Result<Option<Block>, ChainError> {
        Ok(self.db.block(hash)?)
    }

    /// Ancestor hashes and timestamps of a child of `parent` (beacon and median time past).
    fn parts(&self, parent: &Hash) -> (Vec<Hash>, Vec<u64>) {
        let mut hashes = Vec::with_capacity(BEACON_DEPTH);
        let mut times = Vec::with_capacity(MTP_WINDOW);
        let mut cur = Some(*parent);
        while let Some(h) = cur {
            let Some(m) = self.metas.get(&h) else { break };
            if hashes.len() < BEACON_DEPTH {
                hashes.push(h);
            }
            times.push(m.header.timestamp);
            if times.len() >= MTP_WINDOW || m.header.height == 0 {
                break;
            }
            cur = Some(m.header.prev_hash);
        }
        (hashes, times)
    }

    /// Hash of the block 720 below the child of `parent` on the chain that ends at `parent` (the anchor of the held-out seeds, ADR 0142).
    pub(crate) fn heldout_anchor(&self, parent: &Hash, parent_height: u64) -> Option<Hash> {
        let lag = HELDOUT_LAG_BLOCKS;
        let target = (parent_height + 1).checked_sub(lag)?;
        if self.best.get(usize::try_from(parent_height).ok()?) == Some(parent) {
            return self.best.get(usize::try_from(target).ok()?).copied();
        }
        // A side branch: walk its headers back to the height wanted.
        let mut cur = *parent;
        loop {
            let header = &self.metas.get(&cur)?.header;
            if header.height == target {
                return Some(cur);
            }
            cur = header.prev_hash;
        }
    }

    fn with_view<T>(&self, parent: &Hash, f: impl FnOnce(&ChainView<'_>) -> T) -> Option<T> {
        let header = &self.metas.get(parent)?.header;
        let (ancestors, timestamps) = self.parts(parent);
        let view = ChainView {
            chain_id: self.network_id,
            genesis_hash: self.genesis_hash,
            parent: header,
            parent_hash: *parent,
            ancestors: &ancestors,
            timestamps: &timestamps,
            heldout_anchor: self.heldout_anchor(parent, header.height),
            stall_relief_from: self.stall_relief_from,
            stall_relief_scale: self.stall_relief_scale,
            open_lottery_from: self.open_lottery_from,
            asert_half_life: self.asert_half_life,
            founder_release_from: self.founder_release_from,
        };
        Some(f(&view))
    }

    /// The ASERT half-life this chain applies, in seconds (ADR 0153: 1,200 on the mainnet, 3,600 on the testnet and the devnet).
    #[must_use]
    pub fn asert_half_life(&self) -> i64 {
        self.asert_half_life
    }

    /// The first height of the stall relief on this chain (ADR 0151, ADR 0153: 1 on the mainnet).
    #[must_use]
    pub fn stall_relief_from(&self) -> u64 {
        self.stall_relief_from
    }

    /// The factor this chain applies to the waiting time of the stall relief (ADR 0165: 4 on the mainnet, 1 elsewhere).
    #[must_use]
    pub fn stall_relief_scale(&self) -> u64 {
        self.stall_relief_scale
    }

    /// Sets the first height of the stall relief (tests and tools only; a node uses the compiled activation height, ADR 0151).
    pub fn set_stall_relief_from(&mut self, height: u64) {
        self.stall_relief_from = height;
    }

    /// Sets the first height of the open lottery (tests and tools only).
    pub fn set_open_lottery_from(&mut self, height: u64) {
        self.open_lottery_from = height;
    }

    /// Replaces the engines that replay attempts (tests and tools only; the node uses the reference simulators).
    pub fn set_replay(&mut self, replay: std::sync::Arc<dyn AttemptReplay>) {
        self.replay = replay;
    }

    /// Replaces the trainer of the model step (tests and tools only; the node uses the integer model of the AI tables).
    pub fn set_trainer(&mut self, trainer: std::sync::Arc<dyn ModelTrainer>) {
        self.trainer = trainer;
    }

    /// The trainer of the model step.
    #[must_use]
    pub fn trainer(&self) -> std::sync::Arc<dyn ModelTrainer> {
        std::sync::Arc::clone(&self.trainer)
    }

    /// The engines this chain replays attempts with (shared with the share pool).
    #[must_use]
    pub fn replay(&self) -> std::sync::Arc<dyn AttemptReplay> {
        std::sync::Arc::clone(&self.replay)
    }

    /// Smallest valid timestamp for the next block: one second above the median time past.
    #[must_use]
    pub fn next_min_timestamp(&self) -> u64 {
        let (_, times) = self.parts(&self.tip_hash());
        swanomaly_consensus::rules::median_time_past(&times).map_or(0, |m| m + 1)
    }

    /// Consensus fields of the next block (difficulty, draw) on top of the tip, for a block inside the stall grace.
    pub fn expected_next(&self) -> Result<transition::Expected, BlockError> {
        let tip = self.tip_hash();
        self.with_view(&tip, |v| transition::expected_fields(&self.store, v)).unwrap_or(Err(BlockError::Parent))
    }

    /// Consensus fields of the next block on top of the tip when its timestamp is `timestamp` (ADR 0151): after a long
    /// stall the difficulty is lower than [`Chain::expected_next`] says.
    pub fn expected_next_at(&self, timestamp: u64) -> Result<transition::Expected, BlockError> {
        let tip = self.tip_hash();
        self.with_view(&tip, |v| transition::expected_fields_at(&self.store, v, timestamp))
            .unwrap_or(Err(BlockError::Parent))
    }

    /// A block template on top of the tip.
    pub fn template(&self, req: &TemplateRequest) -> Result<Assembled, BlockError> {
        let tip = self.tip_hash();
        self.with_view(&tip, |v| transition::assemble(&self.store, v, req, self.replay.as_ref(), self.trainer.as_ref()))
            .unwrap_or(Err(BlockError::Parent))
    }

    fn connect_tip(&mut self, hash: Hash, block: &Block, now: u64) -> Result<(), ChainError> {
        let parent = self.tip_hash();
        let executed = self
            .with_view(&parent, |v| {
                transition::validate_block(&self.store, v, block, now, self.replay.as_ref(), self.trainer.as_ref())
            })
            .unwrap_or(Err(BlockError::Parent))?;
        self.commit_connected(hash, block, &executed.changes, None)
    }

    /// Commits the writes of a block on top of the tip and records it as the new tip. With `expect_root`, the commit is taken back and
    /// `StateMismatch` returned when the state root is not the one expected.
    fn commit_connected(
        &mut self,
        hash: Hash,
        block: &Block,
        changes: &ChangeSet,
        expect_root: Option<Hash>,
    ) -> Result<(), ChainError> {
        let undo = self.store.commit(changes.clone())?;
        if expect_root.is_some_and(|root| self.store.root() != root) {
            self.store.revert(undo)?;
            return Err(ChainError::StateMismatch);
        }
        let tree = if self.store.rebuilt() { None } else { self.store.last_update().cloned() };
        if let Err(e) = self.db.connect_with_tree(&hash, block, changes, &undo, tree.as_ref()) {
            self.store.revert(undo)?;
            return Err(e.into());
        }
        // Persisted nodes are read back from disk when needed (ADR 0031).
        if let Some(v) = self.store.version() {
            self.store.evict_before(v);
        }
        self.best.push(hash);
        if let Some(info) = self.side.remove(&hash) {
            self.side_bytes = self.side_bytes.saturating_sub(info.bytes);
        }
        Ok(())
    }

    /// Puts back a block that this node connected before and disconnected during a reorganisation, from the writes it had: it was
    /// validated when it first connected, so nothing is replayed. If the state root does not come out as the header's, the block is
    /// validated again in full.
    fn reconnect_tip(&mut self, hash: Hash, block: &Block, changes: &ChangeSet) -> Result<(), ChainError> {
        match self.commit_connected(hash, block, changes, Some(block.header.state_root)) {
            Err(ChainError::StateMismatch) => {
                tracing::error!(
                    height = block.header.height,
                    "restored block does not give its state root; validating it again"
                );
                // These blocks were accepted before: no clock rule applies when putting them back.
                self.connect_tip(hash, block, u64::MAX)
            }
            other => other,
        }
    }

    /// The writes the tip block made: the keys of its undo record with their current values.
    fn tip_changes(&self) -> Result<ChangeSet, ChainError> {
        let undo = self.db.undo(&self.tip_hash())?.ok_or(DbError::Corrupt("undo"))?;
        let writes =
            undo.previous.iter().map(|(k, _)| (k.clone(), self.store.get_raw(k).map(<[u8]>::to_vec))).collect();
        Ok(ChangeSet { writes })
    }

    /// Operator recovery tool: disconnects the last `blocks` blocks of the best chain, one by one, exactly as a reorganisation
    /// would. The blocks stay in the database as a side branch. Never called by a running service on its own.
    pub fn rewind(&mut self, blocks: u32) -> Result<(), ChainError> {
        for _ in 0..blocks {
            if self.height() == 0 {
                break;
            }
            self.disconnect_tip()?;
        }
        Ok(())
    }

    fn disconnect_tip(&mut self) -> Result<Block, ChainError> {
        let hash = self.tip_hash();
        let header = self.tip().clone();
        let undo = self.db.undo(&hash)?.ok_or(DbError::Corrupt("undo"))?;
        let block = self.db.block(&hash)?.ok_or(DbError::Corrupt("bodies"))?;
        self.store.revert(undo.clone())?;
        self.db.disconnect(&hash, header.height, &undo, &header.prev_hash)?;
        if self.store.rebuilt() {
            // A rollback past the pruned history rebuilt the tree: the persisted one no longer
            // matches; it is rebuilt and written again at the next start.
            self.db.invalidate_tree()?;
        }
        self.best.pop();
        let bytes = encode(&block).map_or(0, |b| b.len());
        self.side.insert(hash, SideInfo { height: header.height, prev: header.prev_hash, bytes });
        self.side_bytes = self.side_bytes.saturating_add(bytes);
        Ok(block)
    }

    fn mark_invalid(&mut self, hash: &Hash) {
        let mut stack = vec![*hash];
        while let Some(h) = stack.pop() {
            if let Some(m) = self.metas.get_mut(&h) {
                m.invalid = true;
            }
            stack.extend(self.metas.iter().filter(|(_, m)| m.header.prev_hash == h && !m.invalid).map(|(k, _)| *k));
        }
    }

    /// Whether the genesis time has arrived for a node whose clock reads `now`. Until then nothing is taken for the chain: without this the
    /// future-time rule alone would let block 1 in up to `MAX_FUTURE_DRIFT` seconds early. Only the first block is held back:
    /// once a chain exists, a wrong clock is left to the future-time rule.
    pub fn has_started(&self, now: u64) -> bool {
        self.height() > 0 || self.metas.get(&self.genesis_hash).is_none_or(|g| now >= g.header.timestamp)
    }

    /// Submits a block. `now` is the node clock (Unix seconds), used only by the start rule and the future-time rule.
    pub fn submit(&mut self, block: Block, now: u64) -> Result<Accepted, ChainError> {
        // A node's own rule, not a consensus rule: a block refused here is not marked invalid and may be submitted again. The same error
        // as a block ahead of the clock, so that it is treated the same way everywhere (retried later, never held against the chain).
        if !self.has_started(now) {
            return Err(BlockError::Timestamp(swanomaly_consensus::error::ConsensusError::TimestampTooFarAhead).into());
        }
        self.expire_orphans(now);
        let first = self.submit_one(block, now)?;
        // Connect orphans that were waiting for this block.
        let mut queue: Vec<Hash> = match &first {
            Accepted::Extended { hash, .. } | Accepted::Reorganised { hash, .. } | Accepted::SideChain { hash } => {
                vec![*hash]
            }
            _ => Vec::new(),
        };
        let mut last = first;
        while let Some(parent) = queue.pop() {
            for child in self.take_orphans_of(&parent) {
                if let Ok(outcome) = self.submit_one(child, now) {
                    if let Accepted::Extended { hash, .. }
                    | Accepted::Reorganised { hash, .. }
                    | Accepted::SideChain { hash } = &outcome
                    {
                        queue.push(*hash);
                    }
                    if matches!(outcome, Accepted::Extended { .. } | Accepted::Reorganised { .. }) {
                        last = outcome;
                    }
                }
            }
        }
        Ok(last)
    }

    fn submit_one(&mut self, block: Block, now: u64) -> Result<Accepted, ChainError> {
        let hash = block.header.hash().map_err(|_| BlockError::Encoding)?;
        if let Some(m) = self.metas.get(&hash) {
            return if m.invalid { Err(ChainError::InvalidAncestor) } else { Ok(Accepted::AlreadyKnown) };
        }
        let header = &block.header;
        let Some(parent) = self.metas.get(&header.prev_hash).cloned() else {
            if self.orphans.iter().any(|o| o.hash == hash) {
                return Ok(Accepted::Orphan { parent: header.prev_hash });
            }
            if self.refused.contains(&header.prev_hash) {
                return Err(ChainError::InvalidAncestor);
            }
            // The proof first: a block is kept, and reported valid to the network, only when it carries the work it claims (review F3).
            transition::check_block_cheap(self.network_id, &block)?;
            transition::check_winning_attempt(&block, self.replay.as_ref())?;
            let parent = header.prev_hash;
            self.keep_orphan(hash, block, now);
            return Ok(Accepted::Orphan { parent });
        };
        if parent.invalid {
            return Err(ChainError::InvalidAncestor);
        }
        if header.height != parent.header.height + 1 || header.chain_id != self.network_id {
            return Err(BlockError::Parent.into());
        }
        let total_work = parent.total_work.saturating_add(work(header.difficulty_bits));

        if header.prev_hash == self.tip_hash() {
            // Cheap public check before the full validation: the ticket meets the header's own target.
            let template_hash = header.template().hash().map_err(|_| BlockError::Encoding)?;
            if !ticket_wins_block(
                &ticket(&header.trace_digest, &template_hash),
                header.difficulty_bits,
                header.rarity_bits,
            ) {
                return Err(BlockError::Ticket.into());
            }
            self.connect_tip(hash, &block, now)?;
            let height = block.header.height;
            self.metas.insert(hash, Meta { header: block.header, total_work, invalid: false });
            return Ok(Accepted::Extended { hash, height });
        }

        // A block of a side branch is stored, and its work counted, only after its proof: the cheap checks, then the fields its parent
        // dictates (when the state of the parent can be read without executing anything), then the replay of its winning attempt. A
        // block that claims more work than it did is refused here, before the node disconnects anything (review F1).
        transition::check_block_cheap(self.network_id, &block)?;
        // A block the scratch check refused is not executed again when it is sent again: its header commits to the body (checked just above),
        // and the verdict is a function of the block and of the state after its parent, so it cannot change.
        if self.refused.contains(&hash) {
            return Err(ChainError::InvalidAncestor);
        }
        self.check_fork_fields(&block.header)?;
        transition::check_winning_attempt(&block, self.replay.as_ref())?;
        if let Err(e) = self.check_side_execution(&block) {
            self.remember_refused(hash);
            return Err(e);
        }
        self.db.put_block(&hash, &block)?;
        self.metas.insert(hash, Meta { header: block.header.clone(), total_work, invalid: false });
        self.keep_side(hash, &block);
        if !self.side.contains_key(&hash) {
            // The limits removed the branch of this very block.
            return Ok(Accepted::SideChain { hash });
        }
        if total_work <= self.tip_work() {
            return Ok(Accepted::SideChain { hash });
        }
        self.reorganise(hash, now, false)
    }

    /// Checks the consensus fields of a block of a side branch (table, version, L and b) against the state of its parent, when the parent
    /// is on the best chain within the reorganisation guard and the undo records of the blocks above it are still there: that state is the
    /// tip state with those records applied, read without changing anything. Other blocks (the parent is itself a side block, or too
    /// deep) are checked when their branch is connected.
    fn check_fork_fields(&mut self, header: &BlockHeader) -> Result<(), ChainError> {
        let parent = header.prev_hash;
        let Some(parent_height) = self.metas.get(&parent).map(|m| m.header.height) else { return Ok(()) };
        if !self.on_best(&parent, parent_height) {
            return Ok(());
        }
        let depth = self.height().saturating_sub(parent_height);
        if depth == 0 || depth > self.reorg_guard || !self.ensure_fork_state(&parent, parent_height)? {
            return Ok(());
        }
        let Some(writes) = self.fork_states.get(&parent) else { return Ok(()) };
        let view = Overlay::with_writes(&self.store, writes.clone());
        let expected = self
            .with_view(&parent, |v| transition::expected_fields_over(&view, v, header.timestamp))
            .unwrap_or(Err(BlockError::Parent))?;
        let fields = [
            (header.table_id == expected.table_id, "table_id"),
            (header.table_version == expected.table_version, "table_version"),
            (header.difficulty_bits == expected.difficulty_bits, "difficulty_bits"),
            (header.rarity_bits == expected.rarity_bits, "rarity_bits"),
        ];
        if let Some((_, name)) = fields.iter().find(|(ok, _)| !ok) {
            return Err(BlockError::Header(name).into());
        }
        Ok(())
    }

    /// Keeps the hash of a refused side block, the oldest going out first beyond `MAX_REFUSED`.
    fn remember_refused(&mut self, hash: Hash) {
        if self.refused.insert(hash) {
            self.refused_order.push_back(hash);
        }
        while self.refused_order.len() > MAX_REFUSED {
            if let Some(old) = self.refused_order.pop_front() {
                self.refused.remove(&old);
            }
        }
    }

    /// Checks a block of a side branch that [`Chain::check_fork_fields`] cannot read the parent state for: its parent is itself a side block, or a
    /// best-chain block deeper than the reorganisation guard. The state of the parent is rebuilt on a scratch copy (never the chain's own state),
    /// the fields the parent dictates are compared, and the whole block is executed on it, state root included. Run after the proof of work, since
    /// it costs a copy of the state and an execution.
    ///
    /// It refuses a block only for a reason that is a pure function of the block and the state of its parent, the same function the connection
    /// path runs, and only where the whole result is known: a wrong field, a transaction that does not execute, a payout list that is not valid,
    /// a state root that does not match. Everything else is skipped and left to the connection, as before: a missing undo record (pruned node),
    /// a side branch longer than `MAX_SCRATCH_FORWARD`, a deep fork point beyond `MAX_SCRATCH_REVERT`, a scratch state whose root is not the
    /// header's, a missing engine or trainer, a storage failure. The node clock is not applied (the future-time rule stays with the connection).
    fn check_side_execution(&mut self, block: &Block) -> Result<(), ChainError> {
        #[cfg(test)]
        if !self.scratch_check {
            return Ok(());
        }
        let header = &block.header;
        let parent = header.prev_hash;
        let Some(parent_height) = self.metas.get(&parent).map(|m| m.header.height) else { return Ok(()) };
        if self.on_best(&parent, parent_height) && self.height().saturating_sub(parent_height) <= self.reorg_guard {
            // `check_fork_fields` reads this parent (or skipped it because an undo record is gone: the same here).
            return Ok(());
        }
        let Some(parent_state) = self.scratch_state(&parent) else { return Ok(()) };
        let Some(Ok(expected)) = self.with_view(&parent, |v| {
            transition::expected_fields_over(&Overlay::new(&parent_state), v, header.timestamp)
        }) else {
            return Ok(());
        };
        let fields = [
            (header.table_id == expected.table_id, "table_id"),
            (header.table_version == expected.table_version, "table_version"),
            (header.difficulty_bits == expected.difficulty_bits, "difficulty_bits"),
            (header.rarity_bits == expected.rarity_bits, "rarity_bits"),
        ];
        if let Some((_, name)) = fields.iter().find(|(ok, _)| !ok) {
            return Err(BlockError::Header(name).into());
        }
        let outcome = self.with_view(&parent, |v| {
            transition::validate_block(&parent_state, v, block, u64::MAX, self.replay.as_ref(), self.trainer.as_ref())
        });
        match outcome {
            Some(Ok(executed)) => {
                // The state after this block, for its children.
                let mut child = (*parent_state).clone();
                if child.commit(executed.changes).is_ok()
                    && child.root() == header.state_root
                    && let Ok(hash) = header.hash()
                {
                    // Only the tree nodes of this version: a long branch must not pile up every version in memory.
                    if let Some(v) = child.version() {
                        child.prune(v);
                    }
                    self.keep_scratch(hash, std::sync::Arc::new(child));
                }
                Ok(())
            }
            Some(Err(e)) if scratch_verdict_is_final(&e) => Err(ChainError::Invalid(e)),
            _ => Ok(()),
        }
    }

    /// The state after `target` (a side block, or a best-chain block deeper than the guard) as a scratch copy, or `None` when it cannot be
    /// built within the bounds or checked against the headers. Built from the nearest kept scratch state or best-chain block below it, then the
    /// side blocks above it are executed in order; every state is compared with the state root of its header before it is used.
    fn scratch_state(&mut self, target: &Hash) -> Option<std::sync::Arc<Store>> {
        if let Some(s) = self.scratch.get(target) {
            return Some(std::sync::Arc::clone(s));
        }
        let mut path = Vec::new();
        let mut cur = *target;
        let mut state = loop {
            if let Some(s) = self.scratch.get(&cur) {
                break (**s).clone();
            }
            let m = self.metas.get(&cur)?;
            if m.invalid {
                return None;
            }
            if self.on_best(&cur, m.header.height) {
                break self.best_chain_state(&cur, m.header.height)?;
            }
            if path.len() >= MAX_SCRATCH_FORWARD {
                return None;
            }
            path.push(cur);
            cur = m.header.prev_hash;
        };
        for hash in path.iter().rev() {
            let block = self.db.block(hash).ok()??;
            let executed = self
                .with_view(&block.header.prev_hash, |v| {
                    transition::validate_block(&state, v, &block, u64::MAX, self.replay.as_ref(), self.trainer.as_ref())
                })?
                .ok()?;
            state.commit(executed.changes).ok()?;
            if state.root() != block.header.state_root {
                return None;
            }
            if let Some(v) = state.version() {
                state.prune(v);
            }
        }
        let state = std::sync::Arc::new(state);
        self.keep_scratch(*target, std::sync::Arc::clone(&state));
        Some(state)
    }

    /// The state after the best-chain block `hash` at `height`, as a scratch copy: the tip state with the undo records of the blocks above it
    /// applied to a copy of its values, then a tree built from them (the node's own state is not touched). `None` when an undo record is gone,
    /// the block is more than `MAX_SCRATCH_REVERT` blocks below the tip, or the root does not come out as the header's.
    fn best_chain_state(&self, hash: &Hash, height: u64) -> Option<Store> {
        let tip_height = self.height();
        if tip_height.checked_sub(height)? > MAX_SCRATCH_REVERT {
            return None;
        }
        let mut values: BTreeMap<StateKey, Vec<u8>> =
            self.store.entries().map(|(k, v)| (k.clone(), v.clone())).collect();
        // Newest block first, so that the oldest previous value of a key is the one left.
        for h in (height + 1..=tip_height).rev() {
            let undo = self.db.undo(&self.hash_at(h)?).ok()??;
            for (key, old) in undo.previous {
                match old {
                    Some(bytes) => values.insert(key, bytes),
                    None => values.remove(&key),
                };
            }
        }
        let store = Store::from_values(values).ok()?;
        (store.root() == self.metas.get(hash)?.header.state_root).then_some(store)
    }

    /// Keeps a scratch state, the oldest going out first beyond `MAX_SCRATCH_STATES`.
    fn keep_scratch(&mut self, hash: Hash, state: std::sync::Arc<Store>) {
        if self.scratch.insert(hash, state).is_none() {
            self.scratch_order.push_back(hash);
        }
        while self.scratch_order.len() > MAX_SCRATCH_STATES {
            if let Some(old) = self.scratch_order.pop_front() {
                self.scratch.remove(&old);
            }
        }
    }

    /// Makes sure the state of the best-chain block `fork` is in `fork_states`; false when an undo record needed is gone (pruned mode).
    fn ensure_fork_state(&mut self, fork: &Hash, fork_height: u64) -> Result<bool, ChainError> {
        let tip = self.tip_hash();
        if self.fork_states_tip != tip {
            self.fork_states.clear();
            self.fork_states_tip = tip;
        }
        if self.fork_states.contains_key(fork) {
            return Ok(true);
        }
        let mut writes: BTreeMap<StateKey, Option<Vec<u8>>> = BTreeMap::new();
        // Newest block first, so the oldest previous value of a key is the one that stays.
        for height in (fork_height + 1..=self.height()).rev() {
            let Some(hash) = self.hash_at(height) else { return Ok(false) };
            let Some(undo) = self.db.undo(&hash)? else { return Ok(false) };
            writes.extend(undo.previous);
        }
        if self.fork_states.len() >= MAX_FORK_STATES {
            self.fork_states.clear();
        }
        self.fork_states.insert(*fork, writes);
        Ok(true)
    }

    /// Keeps a block whose parent is unknown. The table is bounded in count, in bytes and in age: the oldest go first.
    fn keep_orphan(&mut self, hash: Hash, block: Block, now: u64) {
        let bytes = encode(&block).map_or(usize::MAX, |b| b.len());
        let (max_count, max_bytes) = self.orphan_limits;
        if bytes > max_bytes {
            return;
        }
        while self.orphans.len() >= max_count || self.orphan_bytes.saturating_add(bytes) > max_bytes {
            let Some(old) = self.orphans.pop_front() else { break };
            self.orphan_bytes = self.orphan_bytes.saturating_sub(old.bytes);
        }
        self.orphan_bytes = self.orphan_bytes.saturating_add(bytes);
        self.orphans.push_back(OrphanEntry { hash, parent: block.header.prev_hash, block, bytes, at: now });
    }

    /// Drops the orphans that waited longer than [`ORPHAN_TTL_SECS`].
    fn expire_orphans(&mut self, now: u64) {
        let (orphans, bytes) = (&mut self.orphans, &mut self.orphan_bytes);
        orphans.retain(|o| {
            let keep = now.saturating_sub(o.at) <= ORPHAN_TTL_SECS;
            if !keep {
                *bytes = bytes.saturating_sub(o.bytes);
            }
            keep
        });
    }

    /// Removes and returns the orphans waiting for `parent`.
    fn take_orphans_of(&mut self, parent: &Hash) -> Vec<Block> {
        let mut taken = Vec::new();
        let mut kept = VecDeque::with_capacity(self.orphans.len());
        for o in self.orphans.drain(..) {
            if o.parent == *parent {
                self.orphan_bytes = self.orphan_bytes.saturating_sub(o.bytes);
                taken.push(o.block);
            } else {
                kept.push_back(o);
            }
        }
        self.orphans = kept;
        taken
    }

    /// Records a block stored off the best chain and removes the lowest ones while the limits are exceeded (never an ancestor of `hash`).
    fn keep_side(&mut self, hash: Hash, block: &Block) {
        let bytes = encode(block).map_or(0, |b| b.len());
        self.side.insert(hash, SideInfo { height: block.header.height, prev: block.header.prev_hash, bytes });
        self.side_bytes = self.side_bytes.saturating_add(bytes);
        let (max_count, max_bytes) = self.side_limits;
        if self.side.len() <= max_count && self.side_bytes <= max_bytes {
            return;
        }
        let mut protected = BTreeSet::new();
        let mut cur = Some(hash);
        while let Some(h) = cur {
            protected.insert(h);
            cur = self.side.get(&h).map(|i| i.prev);
        }
        while self.side.len() > max_count || self.side_bytes > max_bytes {
            let victim = self
                .side
                .iter()
                .filter(|(h, _)| !protected.contains(*h))
                .min_by_key(|(h, i)| (i.height, **h))
                .map(|(h, _)| *h);
            let Some(victim) = victim else { break };
            self.remove_side_subtree(victim);
        }
    }

    /// Forgets a side block and the side blocks that descend from it (they would lose their parent).
    fn remove_side_subtree(&mut self, root: Hash) {
        let mut stack = vec![root];
        while let Some(h) = stack.pop() {
            stack.extend(self.side.iter().filter(|(_, i)| i.prev == h).map(|(k, _)| *k));
            if let Some(info) = self.side.remove(&h) {
                self.side_bytes = self.side_bytes.saturating_sub(info.bytes);
                self.metas.remove(&h);
                if self.scratch.remove(&h).is_some() {
                    self.scratch_order.retain(|x| *x != h);
                }
                if let Err(e) = self.db.delete_block(&h) {
                    tracing::warn!(error = %e, "side block not removed from the database");
                }
            }
        }
    }

    /// Pruned mode (§6.18): drops bodies and undo data more than `keep` blocks below the tip.
    pub fn prune_bodies(&mut self, keep: u64) -> Result<(), ChainError> {
        let h = self.height();
        if h >= keep {
            self.db.prune_below(h - keep + 1)?;
        }
        Ok(())
    }

    /// Sets how many blocks below the tip `balance_after` reads.
    pub fn set_balance_window(&mut self, blocks: u64) {
        self.balance_window = blocks;
    }

    /// Sets the reorganisation guard (policy value of A.3, 720 blocks by default).
    pub fn set_reorg_guard(&mut self, blocks: u64) {
        self.reorg_guard = blocks;
    }

    /// The reorganisation guard in blocks (720 unless set otherwise).
    #[must_use]
    pub fn reorg_guard(&self) -> u64 {
        self.reorg_guard
    }

    /// The heavier branch refused by the 720-block guard, with the blocks it would disconnect.
    #[must_use]
    pub fn pending_reorg(&self) -> Option<(Hash, u64)> {
        self.pending_reorg
    }

    /// Operator confirmation of a refused deep reorganisation (§6.9): switches to `tip`, which
    /// must be the pending branch, and validates every block of it as usual.
    pub fn confirm_reorg(&mut self, tip: &Hash, now: u64) -> Result<Accepted, ChainError> {
        match self.pending_reorg {
            Some((pending, _)) if pending == *tip => {
                // The entry may be old: the chain can have grown since, or another branch can have won. Only a branch that still has more
                // work than the tip is switched to (review 2026-12-19, M3).
                let heavier = self.metas.get(tip).is_some_and(|m| m.total_work > self.tip_work());
                if !heavier {
                    self.pending_reorg = None;
                    return Err(ChainError::NoPendingReorg);
                }
                self.reorganise(*tip, now, true)
            }
            _ => Err(ChainError::NoPendingReorg),
        }
    }

    fn on_best(&self, hash: &Hash, height: u64) -> bool {
        self.hash_at(height) == Some(*hash)
    }

    fn reorganise(&mut self, new_tip: Hash, now: u64, confirmed: bool) -> Result<Accepted, ChainError> {
        let mut branch = Vec::new();
        let mut cur = new_tip;
        loop {
            let m = self.metas.get(&cur).ok_or(DbError::Corrupt("headers"))?;
            if self.on_best(&cur, m.header.height) {
                break;
            }
            branch.push(cur);
            cur = m.header.prev_hash;
        }
        let fork_height = self.metas[&cur].header.height;
        let depth = self.height() - fork_height;
        if depth > self.reorg_guard && !confirmed {
            tracing::error!(depth, tip = %hex::encode(new_tip), "deep reorganisation refused: operator confirmation required (§6.9)");
            self.pending_reorg = Some((new_tip, depth));
            return Err(ChainError::DeepReorg { depth });
        }
        if confirmed {
            tracing::warn!(depth, "deep reorganisation confirmed by the operator");
        }
        self.pending_reorg = None;

        let mut disconnected = Vec::new();
        // What each disconnected block wrote, newest first, so that the old chain can be put back without validating it again.
        let mut written = Vec::new();
        while self.height() > fork_height {
            written.push(self.tip_changes()?);
            disconnected.push(self.disconnect_tip()?);
        }
        for (i, h) in branch.iter().rev().enumerate() {
            let block = self.db.block(h)?.ok_or(DbError::Corrupt("bodies"))?;
            if let Err(e) = self.connect_tip(*h, &block, now) {
                // Restore the original chain, which was valid. A block refused only because it is ahead of the
                // local clock is not marked invalid: a wrong clock must not make the true chain unreachable until restart.
                let clock_only = matches!(
                    &e,
                    ChainError::Invalid(BlockError::Timestamp(
                        swanomaly_consensus::error::ConsensusError::TimestampTooFarAhead
                    ))
                );
                if !clock_only {
                    self.mark_invalid(h);
                }
                for _ in 0..i {
                    self.disconnect_tip()?;
                }
                for (old, changes) in disconnected.iter().zip(&written).rev() {
                    let old_hash = old.header.hash().map_err(|_| BlockError::Encoding)?;
                    self.reconnect_tip(old_hash, old, changes)?;
                }
                return Err(e);
            }
        }
        let height = self.height();
        tracing::warn!(depth, height, "chain reorganised");
        Ok(Accepted::Reorganised { hash: new_tip, height, disconnected })
    }
}
