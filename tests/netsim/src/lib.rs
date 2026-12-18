//! # swanomaly-netsim
//!
//! Deterministic network simulation of Swanomaly (§21.1, §21.4, ADR 0016).
//!
//! Every simulated node runs the node's real chain code (`swanomaly_node::chain::Chain`: the §6.10
//! validation, fork choice, reorganisations, orphans, the 720-block guard) and its real mempool,
//! over pruned in-memory storage. Around them the harness simulates, from one seed:
//!
//! - mining as a Poisson process per node at the rate the consensus difficulty implies
//!   (2^(L/65,536) attempts per block), with tenfold hash-rate jumps and drops;
//! - templates from each node's chain and a real search for a winning nonce; the nodes replay the attempt (ADR 0139) with a stand-in
//!   engine whose trace digest is a hash of the seed, so a million-block run needs no table simulator; a block is published after a
//!   1–5 s delay, with share rounds paid in the next block (each share is a self-contained leaf the nodes replay too);
//! - message latency, network partitions, clock skew and a stream of transactions;
//! - Byzantine peers: a selfish miner that withholds blocks and releases them to override honest
//!   ones, and a peer that publishes invalid blocks (a wrong state root, a trace digest that its nonce does not give, which the replay
//!   refuses, or a skipped model-training step, which the nodes' own training refuses: ADR 0142; the nodes train with a stand-in
//!   trainer that hashes its inputs, so no table simulator runs, and every table of the simulated registry has a model).
//!
//! Faults are invariant violations: an honest node accepting an invalid block or rejecting an
//! honest one, the deep-reorganisation guard firing, honest nodes disagreeing six blocks deep
//! once the network is calm or on the final tip, value not conserved (balances plus the pending
//! round pool must equal the testnet allocation plus the mined supply, which must follow the
//! emission schedule), a mean block time more than 5% away from 120 s, or a table draw out of
//! proportion with the weights.
//!
//! Randomness comes from `ChaCha8` substreams and delays use fixed-point `ln`, so a seed
//! reproduces the same run on every platform.

pub mod store;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use borsh::BorshDeserialize;
use serde_json::{Value, json};

use swanomaly_consensus::difficulty::work;
use swanomaly_consensus::emission::{Ramp, mined_through_with};
use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_block, ticket_wins_share, trace_digest};
use swanomaly_consensus::rules::{minimum_fee, select_paid_shares};
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_fixmath::trans::ln;
use swanomaly_mempool::{Mempool, MempoolConfig, StoreView};
use swanomaly_node::chain::{Accepted, Chain, ChainError};
use swanomaly_node::devnet::DevnetKeys;
use swanomaly_primitives::block::{Block, BlockBody, ShareLeaf};
use swanomaly_primitives::hash::{Hash, encode, tagged_hash};
use swanomaly_primitives::params::{
    CYGNETS_PER_SWNM, DEEP_REORG_GUARD, MAX_BLOCK_SIZE, MINING_CAP, SLOW_START_BLOCKS, TARGET_BLOCK_TIME,
};
use swanomaly_primitives::state::{Account, StateKind};
use swanomaly_primitives::transaction::{KeySignature, SignedTransaction, Transaction, TxKind};
use swanomaly_primitives::{Address, Network};
use swanomaly_prng::Prng;
use swanomaly_state::Overlay;
use swanomaly_state::genesis::{self, Genesis};
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};
use swanomaly_state::train::{HeldoutSums, ModelTrainer, StandInTrainer, TrainError, TrainRequest, Trained};
use swanomaly_state::transition::{Assembled, TemplateRequest};

use crate::store::MemStore;

/// The invalid-block peer's trainer when it skips the step: it hands the weights back as they came and scores nothing.
struct SkipsTraining;

impl ModelTrainer for SkipsTraining {
    fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        Ok(Trained { weights: r.weights.to_vec(), heldout: HeldoutSums::default() })
    }
}

/// The stand-in engine of the simulation: the trace digest is a hash of the seed and every attempt reaches both rarity thresholds, so
/// the ticket alone decides. A block whose nonce does not give its stated trace digest is still refused by the replay.
#[derive(Debug, Clone, Copy)]
struct StandIn;

impl AttemptReplay for StandIn {
    fn replay(
        &self,
        _table_id: u32,
        _table_version: u32,
        seed: &Hash,
        _rarity_bits: i64,
    ) -> Result<Replayed, ReplayError> {
        Ok(Replayed { trace_digest: trace_digest(seed), wins_block: true, wins_share: true })
    }
}

/// Scenario settings. Times are simulated seconds.
#[derive(Debug, Clone)]
pub struct Config {
    /// Seed of every random choice.
    pub seed: u64,
    /// Stop once honest node 0 reaches this height.
    pub blocks: u64,
    /// Honest full nodes.
    pub honest: usize,
    /// Hash share of the selfish miner in millionths (0 = no selfish miner).
    pub selfish_ppm: u64,
    /// Network hash rate in attempts per second (difficulty settles near log2(rate × 120) bits).
    pub hashrate: u64,
    /// Message latency range in milliseconds.
    pub latency_ms: (u64, u64),
    /// Largest node clock skew in seconds.
    pub skew_s: u64,
    /// A partition starts every this many seconds (0 = never) and lasts `partition_len_s`.
    pub partition_every_s: u64,
    /// Partition length.
    pub partition_len_s: u64,
    /// Hash-rate shock period: ×10, back, ÷10, back (0 = never).
    pub shock_every_s: u64,
    /// The invalid-block peer publishes every this many seconds (0 = never).
    pub invalid_every_s: u64,
    /// A transaction is sent every this many seconds (0 = never).
    pub tx_every_s: u64,
    /// Probability in millionths that a template pays a share round.
    pub share_round_ppm: u64,
    /// Blocks of state, bodies and undo data kept (pruned mode).
    pub keep_blocks: u64,
    /// Run the mainnet emission ramp (the devnet genesis has none), so that a long run covers the
    /// slow start as well as the end of the launch fund (ADR 0087, ADR 0099).
    pub mainnet_ramp: bool,
}

impl Config {
    /// The scenario of §21.4 at a given length: four honest nodes and a selfish miner with 25%,
    /// partitions every two days, hash-rate shocks every
    /// week, one invalid block a day, a transaction every ten minutes.
    #[must_use]
    pub fn standard(seed: u64, blocks: u64) -> Config {
        Config {
            seed,
            blocks,
            honest: 4,
            selfish_ppm: 250_000,
            hashrate: 546,
            latency_ms: (50, 800),
            skew_s: 20,
            partition_every_s: 2 * 86_400,
            partition_len_s: 1_200,
            shock_every_s: 7 * 86_400,
            invalid_every_s: 86_400,
            tx_every_s: 600,
            share_round_ppm: 100_000,
            keep_blocks: 1_000,
            mainnet_ramp: false,
        }
    }
}

#[derive(Debug)]
enum Kind {
    Find { node: usize, epoch: u64 },
    Publish { node: usize, block: Rc<Block> },
    Deliver { node: usize, block: Rc<Block> },
    DeliverTx { node: usize, tx: Rc<SignedTransaction> },
    Tick,
    Shock,
    PartitionStart,
    PartitionEnd,
    Invalid,
}

struct Node {
    chain: Chain<MemStore>,
    mempool: Mempool,
    share_ppm: u64,
    selfish: bool,
    withheld: Vec<Rc<Block>>,
    epoch: u64,
    pending: bool,
    skew: i64,
    group: u8,
    miner: Address,
    pruned_at: u64,
}

#[derive(Debug, Default)]
struct Stats {
    found: u64,
    published: u64,
    side_blocks: u64,
    orphans: u64,
    reorgs: u64,
    max_reorg: u64,
    invalid_published: u64,
    bad_training_published: u64,
    invalid_rejected: u64,
    txs_sent: u64,
    partitions: u64,
    shocks: u64,
    share_rounds: u64,
    min_l: i64,
    max_l: i64,
}

/// Outcome of a run.
#[derive(Debug)]
pub struct Report {
    /// Summary as JSON.
    pub summary: Value,
    /// Invariant violations (empty when the run is clean).
    pub faults: Vec<String>,
}

const MAX_FAULTS: usize = 100;
const ALLOCATION: u64 = 2_000 * CYGNETS_PER_SWNM;

/// Exponential delay with the given mean, from a uniform draw in (0, 1] and fixed-point ln.
fn exp_ms(rng: &mut Prng, mean_ms: u128) -> u64 {
    let minus_ln = u128::try_from(-ln(rng.unit_open_closed()).raw()).unwrap_or(0);
    u64::try_from((minus_ln * mean_ms) >> 32).unwrap_or(u64::MAX)
}

fn seed_bytes(seed: u64, label: &str) -> [u8; 32] {
    tagged_hash("swanomaly/netsim/seed", &[label.as_bytes(), &seed.to_le_bytes()].concat())
}

struct Sim {
    cfg: Config,
    keys: DevnetKeys,
    genesis_time: u64,
    ramp: Ramp,
    nodes: Vec<Node>,
    queue: BTreeMap<(u64, u64), Kind>,
    seq: u64,
    now_ms: u64,
    rng_mine: Prng,
    rng_net: Prng,
    rng_misc: Prng,
    hash_num: u64,
    hash_den: u64,
    shock_phase: u8,
    partitioned: bool,
    partition_end_ms: u64,
    last_heal_ms: u64,
    mining: bool,
    poison: BTreeSet<Hash>,
    invalid_miner: Address,
    users: Vec<KeyPair>,
    pending_tx_nonce: Option<u64>,
    pending_tx_since_ms: u64,
    supply_checked_at: u64,
    stats: Stats,
    faults: Vec<String>,
}

impl Sim {
    fn new(cfg: Config) -> anyhow::Result<Sim> {
        let keys = DevnetKeys::derive()?;
        let mut genesis_config = keys.genesis_config()?;
        if cfg.mainnet_ramp {
            genesis_config.tokenomics.slow_start_blocks = SLOW_START_BLOCKS;
        }
        // Every table trains in the simulation (the stand-in trainer does not care which task a table has): each block then runs the step
        // of ADR 0142 and the windows close every 720 blocks, whichever table is drawn.
        let template = swanomaly_node::train::default_training(0, |_| true).models.remove(0);
        genesis_config.training.models = genesis_config
            .tables
            .iter()
            .map(|t| genesis::ModelGenesis { table_id: t.table_id, ..template.clone() })
            .collect();
        let ramp = Ramp::of(&genesis_config.tokenomics);
        let g: Genesis = genesis::build(&genesis_config)?;
        let mut rng_misc = Prng::substream(&seed_bytes(cfg.seed, "misc"), 0);
        let honest_share = (1_000_000 - cfg.selfish_ppm) / u64::try_from(cfg.honest.max(1))?;
        let mut nodes = Vec::new();
        let total = cfg.honest + usize::from(cfg.selfish_ppm > 0);
        for i in 0..total {
            let selfish = i >= cfg.honest;
            let mut chain = Chain::open(MemStore::default(), Some(&g))?;
            chain.set_replay(std::sync::Arc::new(StandIn));
            chain.set_trainer(std::sync::Arc::new(StandInTrainer));
            let skew_range = u32::try_from(2 * cfg.skew_s + 1)?;
            let skew = i64::from(rng_misc.below(skew_range)) - i64::try_from(cfg.skew_s)?;
            nodes.push(Node {
                chain,
                mempool: Mempool::new(MempoolConfig::new(Network::Devnet.chain_id())),
                share_ppm: if selfish { cfg.selfish_ppm } else { honest_share },
                selfish,
                withheld: Vec::new(),
                epoch: 0,
                pending: false,
                skew,
                group: 0,
                miner: KeyPair::from_secret(&tagged_hash("swanomaly/netsim/miner", &[u8::try_from(i)?])).address(),
                pruned_at: 0,
            });
        }
        Ok(Sim {
            genesis_time: g.block.header.timestamp,
            ramp,
            users: (0..5u8).map(|i| KeyPair::from_secret(&tagged_hash("swanomaly/netsim/user", &[i]))).collect(),
            invalid_miner: KeyPair::from_secret(&tagged_hash("swanomaly/netsim/invalid", b"peer")).address(),
            rng_mine: Prng::substream(&seed_bytes(cfg.seed, "mine"), 0),
            rng_net: Prng::substream(&seed_bytes(cfg.seed, "net"), 0),
            rng_misc,
            cfg,
            keys,
            nodes,
            queue: BTreeMap::new(),
            seq: 0,
            now_ms: 0,
            hash_num: 1,
            hash_den: 1,
            shock_phase: 0,
            partitioned: false,
            partition_end_ms: 0,
            last_heal_ms: 0,
            mining: true,
            poison: BTreeSet::new(),
            pending_tx_nonce: None,
            pending_tx_since_ms: 0,
            supply_checked_at: 0,
            stats: Stats { min_l: i64::MAX, max_l: i64::MIN, ..Stats::default() },
            faults: Vec::new(),
        })
    }

    fn fault(&mut self, message: &str) {
        if self.faults.len() < MAX_FAULTS {
            self.faults.push(format!("t={}s: {message}", self.now_ms / 1000));
        }
    }

    fn push(&mut self, at_ms: u64, kind: Kind) {
        self.seq += 1;
        self.queue.insert((at_ms, self.seq), kind);
    }

    fn now_s(&self) -> u64 {
        self.genesis_time + self.now_ms / 1000
    }

    fn clock(&self, n: usize) -> u64 {
        self.now_s().saturating_add_signed(self.nodes[n].skew)
    }

    fn schedule_mining(&mut self, n: usize) {
        if !self.mining || self.nodes[n].pending {
            return;
        }
        self.nodes[n].epoch += 1;
        let Ok(expected) = self.nodes[n].chain.expected_next() else { return };
        let w = u128::try_from(work(expected.difficulty_bits)).unwrap_or(u128::MAX);
        let rate = u128::from(self.cfg.hashrate) * u128::from(self.hash_num) * u128::from(self.nodes[n].share_ppm)
            / u128::from(self.hash_den);
        let mean_ms = w.saturating_mul(1_000_000_000) / rate.max(1);
        let delay = exp_ms(&mut self.rng_mine, mean_ms);
        let epoch = self.nodes[n].epoch;
        self.push(self.now_ms.saturating_add(delay), Kind::Find { node: n, epoch });
    }

    fn latency(&mut self) -> u64 {
        let (lo, hi) = self.cfg.latency_ms;
        lo + u64::from(self.rng_net.below(u32::try_from(hi - lo + 1).unwrap_or(1)))
    }

    fn arrival(&mut self, from: usize, to: usize) -> u64 {
        let mut at = self.now_ms + self.latency();
        if self.partitioned && self.nodes[from].group != self.nodes[to].group {
            at = at.max(self.partition_end_ms + self.latency());
        }
        at
    }

    fn broadcast(&mut self, from: usize, block: &Rc<Block>) {
        for to in 0..self.nodes.len() {
            if to != from {
                let at = self.arrival(from, to);
                self.push(at, Kind::Deliver { node: to, block: Rc::clone(block) });
            }
        }
    }

    /// Finds a nonce whose attempt (digest of the stand-in engine) wins `wins` for the template hash.
    fn find_nonce(template_hash: &Hash, wins: impl Fn(&Hash) -> bool) -> anyhow::Result<([u8; 32], Hash)> {
        (0u64..u64::MAX)
            .map(|k| tagged_hash("swanomaly/netsim/nonce", &[&k.to_le_bytes()[..], &template_hash[..]].concat()))
            .map(|nonce| (nonce, trace_digest(&attempt_seed(template_hash, &nonce))))
            .find(|(_, d)| wins(d))
            .ok_or_else(|| anyhow::anyhow!("no attempt"))
    }

    /// The paid shares of the round of node n's tip: a few users each made one attempt on a template of the tip's round.
    fn share_round(&mut self, n: usize) -> anyhow::Result<Vec<ShareLeaf>> {
        let tip = self.nodes[n].chain.tip().clone();
        if tip.height == 0 {
            return Ok(Vec::new());
        }
        let mut leaves = Vec::new();
        for user in self.users.iter().take(1 + usize::try_from(self.rng_misc.below(4))?) {
            let mut template = tip.template();
            template.miner = user.address();
            let th = template.hash()?;
            let (nonce, d) =
                Self::find_nonce(&th, |d| ticket_wins_share(&ticket(d, &th), tip.difficulty_bits, tip.rarity_bits))?;
            leaves.push(ShareLeaf { template, nonce, trace_digest: d, ticket: ticket(&d, &th) });
        }
        self.stats.share_rounds += 1;
        Ok(select_paid_shares(leaves))
    }

    /// Searches a winning nonce for a template and wraps it into a block. `forge` states a trace digest that the nonce does not give.
    fn seal(a: &Assembled, payouts: Vec<ShareLeaf>, forge: bool) -> anyhow::Result<Block> {
        let t = &a.template;
        let th = t.hash()?;
        let (nonce, d) = if forge {
            // A digest that wins the ticket but that no replay of the nonce gives.
            let (fake, _) =
                Self::find_nonce(&th, |d| ticket_wins_block(&ticket(d, &th), t.difficulty_bits, t.rarity_bits))?;
            let d = (0u64..u64::MAX)
                .map(|k| tagged_hash("swanomaly/netsim/lie", &[&k.to_le_bytes()[..], &th[..]].concat()))
                .find(|d| ticket_wins_block(&ticket(d, &th), t.difficulty_bits, t.rarity_bits))
                .ok_or_else(|| anyhow::anyhow!("no ticket"))?;
            (fake, d)
        } else {
            Self::find_nonce(&th, |d| ticket_wins_block(&ticket(d, &th), t.difficulty_bits, t.rarity_bits))?
        };
        Ok(Block {
            header: t.clone().into_header(d, nonce),
            body: BlockBody { transactions: a.executed.transactions.clone(), share_payouts: payouts },
        })
    }

    fn template(&mut self, n: usize, miner: Address, with_shares: bool) -> anyhow::Result<(Assembled, Vec<ShareLeaf>)> {
        let payouts = if with_shares { self.share_round(n)? } else { Vec::new() };
        let node = &self.nodes[n];
        let view = StoreView { store: node.chain.store(), next_height: node.chain.height() + 1 };
        let req = TemplateRequest {
            miner,
            timestamp: self.clock(n).max(node.chain.next_min_timestamp()),
            candidates: node.mempool.select(&view, MAX_BLOCK_SIZE),
            share_payouts: payouts.clone(),
        };
        let assembled = node.chain.template(&req).map_err(|e| anyhow::anyhow!("template: {e}"))?;
        Ok((assembled, payouts))
    }

    fn on_find(&mut self, n: usize, epoch: u64) -> anyhow::Result<()> {
        if !self.mining || epoch != self.nodes[n].epoch || self.nodes[n].pending {
            return Ok(());
        }
        let with_shares = self.rng_misc.below(1_000_000) < u32::try_from(self.cfg.share_round_ppm)?;
        let miner = self.nodes[n].miner;
        let (assembled, payouts) = self.template(n, miner, with_shares)?;
        let block = Rc::new(Self::seal(&assembled, payouts, false)?);
        self.stats.found += 1;
        self.nodes[n].pending = true;
        let delay = 1_000 + u64::from(self.rng_misc.below(4_001));
        self.push(self.now_ms + delay, Kind::Publish { node: n, block });
        Ok(())
    }

    fn on_publish(&mut self, n: usize, block: &Rc<Block>) {
        self.nodes[n].pending = false;
        self.stats.published += 1;
        self.accept(n, block);
        if self.nodes[n].selfish {
            self.nodes[n].withheld.push(Rc::clone(block));
        } else {
            self.broadcast(n, block);
        }
        self.schedule_mining(n);
    }

    fn accept(&mut self, n: usize, block: &Rc<Block>) {
        let hash = block.header.hash().unwrap_or_default();
        let poisoned = self.poison.contains(&hash);
        let honest = !self.nodes[n].selfish;
        let clock = self.clock(n);
        let outcome = self.nodes[n].chain.submit((**block).clone(), clock);
        match outcome {
            Ok(Accepted::Extended { height, .. }) => self.after_tip_change(n, height, 0, &[], poisoned && honest),
            Ok(Accepted::Reorganised { height, disconnected, .. }) => {
                let depth = u64::try_from(disconnected.len()).unwrap_or(u64::MAX);
                let txs: Vec<SignedTransaction> =
                    disconnected.iter().flat_map(|b| b.body.transactions.iter().cloned()).collect();
                self.after_tip_change(n, height, depth, &txs, poisoned && honest);
            }
            Ok(Accepted::SideChain { .. }) => self.stats.side_blocks += 1,
            Ok(Accepted::Orphan { .. }) => self.stats.orphans += 1,
            Ok(Accepted::AlreadyKnown) => {}
            Err(ChainError::Invalid(_) | ChainError::InvalidAncestor) if poisoned => {
                if honest {
                    self.stats.invalid_rejected += 1;
                }
            }
            Err(ChainError::DeepReorg { depth }) => {
                self.fault(&format!("node {n}: deep reorganisation guard ({depth} blocks)"));
            }
            Err(e) => {
                if honest {
                    self.fault(&format!("node {n} rejected an honest block at height {}: {e}", block.header.height));
                }
            }
        }
    }

    fn after_tip_change(&mut self, n: usize, height: u64, depth: u64, readd: &[SignedTransaction], poisoned: bool) {
        if poisoned {
            self.fault(&format!("node {n} accepted an invalid block at height {height}"));
        }
        if depth > 0 {
            self.stats.reorgs += 1;
            self.stats.max_reorg = self.stats.max_reorg.max(depth);
            if depth > DEEP_REORG_GUARD {
                self.fault(&format!("node {n} reorganised {depth} blocks"));
            }
            if !self.nodes[n].selfish {
                let first = height.saturating_sub(depth + 1);
                let bad: Vec<u64> = (first..=height)
                    .filter(|h| self.nodes[n].chain.hash_at(*h).is_some_and(|x| self.poison.contains(&x)))
                    .collect();
                if !bad.is_empty() {
                    self.fault(&format!("node {n} has invalid blocks at heights {bad:?}"));
                }
            }
        }
        if n == 0 {
            let l = self.nodes[0].chain.tip().difficulty_bits;
            self.stats.min_l = self.stats.min_l.min(l);
            self.stats.max_l = self.stats.max_l.max(l);
            if std::env::var_os("SWANOMALY_NETSIM_TRACE").is_some() && height.is_multiple_of(250) {
                let tip = self.nodes[0].chain.tip();
                let lag = i128::from(tip.timestamp) - i128::from(self.genesis_time) - i128::from(height) * 120;
                eprintln!(
                    "h={height} day={} lag_h={} L_bits={}.{:02} hash={}/{} partitioned={}",
                    (tip.timestamp - self.genesis_time) / 86_400,
                    lag / 3_600,
                    l >> 16,
                    ((l & 0xFFFF) * 100) >> 16,
                    self.hash_num,
                    self.hash_den,
                    self.partitioned
                );
            }
        }
        let node = &mut self.nodes[n];
        let view = StoreView { store: node.chain.store(), next_height: node.chain.height() + 1 };
        node.mempool.on_block(&[], &view);
        node.mempool.readd(readd.to_vec(), &view);
        self.schedule_mining(n);
    }

    fn on_deliver(&mut self, n: usize, block: &Rc<Block>) {
        self.accept(n, block);
        if self.nodes[n].selfish && !self.nodes[n].withheld.is_empty() {
            let public = block.header.height;
            let lead = self.nodes[n].withheld.last().map_or(0, |b| b.header.height).saturating_sub(public);
            let withheld = std::mem::take(&mut self.nodes[n].withheld);
            let (release, keep): (Vec<_>, Vec<_>) =
                withheld.into_iter().partition(|b| lead <= 1 || b.header.height <= public);
            self.nodes[n].withheld = keep;
            for b in &release {
                self.broadcast(n, b);
            }
        }
    }

    fn on_tick(&mut self) -> anyhow::Result<()> {
        // Transactions: one faucet transfer at a time, the next once node 0 has confirmed it.
        let faucet = self.keys.faucet.address();
        let nonce = Overlay::new(self.nodes[0].chain.store()).account(&faucet)?.nonce;
        // A transaction lost in a reorganisation is sent again after an hour.
        let stale = self.now_ms > self.pending_tx_since_ms + 3_600_000;
        if self.cfg.tx_every_s > 0 && (stale || self.pending_tx_nonce.is_none_or(|p| nonce > p)) {
            let to = self.users[usize::try_from(self.rng_misc.below(5))?].address();
            let tx = Rc::new(self.transfer(nonce, to)?);
            self.pending_tx_nonce = Some(nonce);
            self.pending_tx_since_ms = self.now_ms;
            self.stats.txs_sent += 1;
            for to_node in 0..self.cfg.honest {
                let at = self.now_ms + self.latency();
                self.push(at, Kind::DeliverTx { node: to_node, tx: Rc::clone(&tx) });
            }
        }
        // Pruned mode.
        for node in &mut self.nodes {
            let h = node.chain.height();
            if h >= node.pruned_at + self.cfg.keep_blocks {
                node.chain.prune_state(self.cfg.keep_blocks);
                node.chain.storage_mut().prune_below(h.saturating_sub(self.cfg.keep_blocks));
                node.pruned_at = h;
            }
        }
        // Common prefix six blocks deep once the network has been calm for 30 minutes.
        if !self.partitioned && self.now_ms >= self.last_heal_ms + 1_800_000 {
            let min_h = (0..self.cfg.honest).map(|i| self.nodes[i].chain.height()).min().unwrap_or(0);
            if min_h > 6 {
                let h = min_h - 6;
                let hashes: BTreeSet<Option<Hash>> =
                    (0..self.cfg.honest).map(|i| self.nodes[i].chain.hash_at(h)).collect();
                if hashes.len() > 1 {
                    self.fault(&format!("honest nodes disagree at height {h}"));
                }
            }
        }
        let h0 = self.nodes[0].chain.height();
        if h0 >= self.supply_checked_at + 1_000 {
            self.check_supply(0)?;
            self.supply_checked_at = h0;
        }
        Ok(())
    }

    fn transfer(&self, nonce: u64, to: Address) -> anyhow::Result<SignedTransaction> {
        let k = &self.keys.faucet;
        let make = |fee: u64| -> anyhow::Result<SignedTransaction> {
            let tx = Transaction {
                chain_id: Network::Devnet.chain_id(),
                sender: k.address(),
                nonce,
                fee,
                kind: TxKind::Transfer { to, amount: 1_000, memo: vec![] },
            };
            let id = tx.id()?;
            Ok(SignedTransaction { tx, signatures: vec![KeySignature::ed25519(0, k.public_key(), k.sign(&id))] })
        };
        make(minimum_fee(encode(&make(0)?)?.len()))
    }

    fn check_supply(&mut self, n: usize) -> anyhow::Result<()> {
        let store = self.nodes[n].chain.store();
        let totals = Overlay::new(store).chain_totals()?;
        let mut balances: u128 = 0;
        for (_, v) in store.iter_kind(StateKind::Account) {
            balances += u128::from(Account::try_from_slice(v)?.balance);
        }
        let expected = u128::from(ALLOCATION) + u128::from(totals.mined_supply);
        if totals.mined_supply != mined_through_with(self.ramp, totals.height) || totals.mined_supply > MINING_CAP {
            self.fault(&format!(
                "mined supply {} differs from the schedule at height {}",
                totals.mined_supply, totals.height
            ));
        }
        if balances + u128::from(totals.round_pool) != expected {
            self.fault(&format!(
                "value not conserved at height {}: {balances} + {} != {expected}",
                totals.height, totals.round_pool
            ));
        }
        Ok(())
    }

    fn on_invalid(&mut self) -> anyhow::Result<()> {
        let miner = self.invalid_miner;
        // Three kinds in turn: a wrong state root, a lying trace digest, a skipped training step (ADR 0142).
        let kind = self.stats.invalid_published % 3;
        let forge = kind == 1;
        let skip = kind == 2;
        // The template of a node that skips the training step: only node 0's trainer is swapped, around this one call.
        let own = self.nodes[0].chain.trainer();
        if skip {
            self.nodes[0].chain.set_trainer(std::sync::Arc::new(SkipsTraining));
        }
        let built = self.template(0, miner, false);
        self.nodes[0].chain.set_trainer(own);
        let (mut assembled, _) = built?;
        let table = assembled.template.table_id;
        // Skipping only differs from training when the drawn table has a model; otherwise this one is a wrong root.
        let trains = Overlay::new(self.nodes[0].chain.store()).model(table)?.is_some();
        let bad_training = skip && trains;
        if bad_training {
            self.stats.bad_training_published += 1;
        } else if !forge {
            // A wrong state root under a genuine attempt: the execution refuses it.
            assembled.template.state_root =
                tagged_hash("swanomaly/netsim/bad-root", &self.stats.invalid_published.to_le_bytes());
        }
        let block = Rc::new(Self::seal(&assembled, Vec::new(), forge)?);
        self.poison.insert(block.header.hash()?);
        self.stats.invalid_published += 1;
        for to in 0..self.cfg.honest {
            let at = self.now_ms + self.latency();
            self.push(at, Kind::Deliver { node: to, block: Rc::clone(&block) });
        }
        Ok(())
    }

    fn reschedule_all(&mut self) {
        for n in 0..self.nodes.len() {
            self.schedule_mining(n);
        }
    }

    fn step(&mut self, kind: Kind) -> anyhow::Result<()> {
        let periodic = |s: &mut Sim, every: u64, k: Kind| {
            if s.mining && every > 0 {
                s.push(s.now_ms + every * 1_000, k);
            }
        };
        match kind {
            Kind::Find { node, epoch } => self.on_find(node, epoch)?,
            Kind::Publish { node, block } => self.on_publish(node, &block),
            Kind::Deliver { node, block } => self.on_deliver(node, &block),
            Kind::DeliverTx { node, tx } => {
                let n = &mut self.nodes[node];
                let view = StoreView { store: n.chain.store(), next_height: n.chain.height() + 1 };
                let _ = n.mempool.insert((*tx).clone(), &view);
            }
            Kind::Tick => {
                if self.mining {
                    self.on_tick()?;
                    periodic(self, 600, Kind::Tick);
                }
            }
            Kind::Shock => {
                if self.mining {
                    self.shock_phase = (self.shock_phase + 1) % 4;
                    (self.hash_num, self.hash_den) = match self.shock_phase {
                        1 => (10, 1),
                        3 => (1, 10),
                        _ => (1, 1),
                    };
                    self.stats.shocks += 1;
                    self.reschedule_all();
                    periodic(self, self.cfg.shock_every_s, Kind::Shock);
                }
            }
            Kind::PartitionStart => {
                if self.mining {
                    self.partitioned = true;
                    self.partition_end_ms = self.now_ms + self.cfg.partition_len_s * 1_000;
                    let offset = usize::try_from(self.stats.partitions)?;
                    for (i, node) in self.nodes.iter_mut().enumerate() {
                        node.group = u8::from((i + offset) % 2 == 1);
                    }
                    self.stats.partitions += 1;
                    let end = self.partition_end_ms;
                    self.push(end, Kind::PartitionEnd);
                }
            }
            Kind::PartitionEnd => {
                self.partitioned = false;
                self.last_heal_ms = self.now_ms;
                periodic(self, self.cfg.partition_every_s, Kind::PartitionStart);
            }
            Kind::Invalid => {
                if self.mining {
                    self.on_invalid()?;
                    periodic(self, self.cfg.invalid_every_s, Kind::Invalid);
                }
            }
        }
        Ok(())
    }

    fn drain(&mut self) -> anyhow::Result<()> {
        while let Some(((t, _), kind)) = self.queue.pop_first() {
            // Once mining has stopped, scheduled scenario events (shocks, partitions, outages,
            // ticks) are skipped without moving the clock, so the final tie-breaking block is not
            // stamped days after the last real block.
            let scenario =
                matches!(kind, Kind::Tick | Kind::Shock | Kind::PartitionStart | Kind::PartitionEnd | Kind::Invalid);
            if self.mining || !scenario {
                self.now_ms = t;
            }
            if self.mining && self.nodes[0].chain.height() >= self.cfg.blocks {
                self.mining = false;
            }
            self.step(kind)?;
        }
        Ok(())
    }

    fn run(mut self) -> anyhow::Result<Report> {
        let started = std::time::Instant::now();
        self.push(600_000, Kind::Tick);
        for (every, kind) in [
            (self.cfg.shock_every_s, Kind::Shock),
            (self.cfg.partition_every_s, Kind::PartitionStart),
            (self.cfg.invalid_every_s, Kind::Invalid),
        ] {
            if every > 0 {
                self.push(every * 1_000, kind);
            }
        }
        self.reschedule_all();
        self.drain()?;

        // Ties at the very end: let honest node 0 extend until every honest node agrees.
        for _ in 0..20 {
            let tips: BTreeSet<Hash> = (0..self.cfg.honest).map(|i| self.nodes[i].chain.tip_hash()).collect();
            if tips.len() == 1 {
                break;
            }
            let (assembled, _) = self.template(0, self.nodes[0].miner, false)?;
            let block = Rc::new(Self::seal(&assembled, Vec::new(), false)?);
            self.accept(0, &block);
            self.broadcast(0, &block);
            self.drain()?;
        }
        self.finish(started)
    }

    fn finish(mut self, started: std::time::Instant) -> anyhow::Result<Report> {
        let tips: BTreeSet<Hash> = (0..self.cfg.honest).map(|i| self.nodes[i].chain.tip_hash()).collect();
        if tips.len() != 1 {
            self.fault(&format!("honest nodes end on {} different tips", tips.len()));
        }
        self.check_supply(0)?;
        let chain = &self.nodes[0].chain;
        let height = chain.height();
        let elapsed = chain.tip().timestamp - self.genesis_time;
        let mean_ms = u128::from(elapsed) * 1_000 / u128::from(height.max(1));
        let target_ms = u128::from(TARGET_BLOCK_TIME) * 1_000;
        let mut late = Vec::new();
        if height >= 10_000 && (mean_ms * 100 < target_ms * 95 || mean_ms * 100 > target_ms * 105) {
            late.push(format!("mean block time {mean_ms} ms is more than 5% away from 120 s"));
        }
        // Draw proportions: chi-square against the genesis weights, 225 degrees of freedom.
        let weights: BTreeMap<u32, u64> =
            Overlay::new(chain.store()).draw_candidates()?.into_iter().map(|c| (c.table_id, c.weight)).collect();
        let total_w: u64 = weights.values().sum();
        let mut counts: BTreeMap<u32, u64> = BTreeMap::new();
        for h in 1..=height {
            if let Some(hd) = chain.hash_at(h).and_then(|x| chain.header(&x)) {
                *counts.entry(hd.table_id).or_default() += 1;
            }
        }
        let mut chi2_milli: u128 = 0;
        for (t, w) in &weights {
            let o = i128::from(*counts.get(t).unwrap_or(&0));
            let d = o * i128::from(total_w) - i128::from(height) * i128::from(*w);
            let denom = u128::from(height) * u128::from(*w) * u128::from(total_w);
            chi2_milli += (d.unsigned_abs() * d.unsigned_abs() * 1_000) / denom.max(1);
        }
        let chi2 = chi2_milli / 1_000;
        if height >= 10_000 && chi2 > 352 {
            late.push(format!("table draws out of proportion: chi-square {chi2} over 225 degrees of freedom"));
        }
        let confirmed = Overlay::new(chain.store()).account(&self.keys.faucet.address())?.nonce;
        // Selfish-mining revenue: share of best-chain blocks won by the selfish miner (Q-08).
        let selfish_miner = self.nodes.iter().find(|n| n.selfish).map(|n| n.miner);
        let selfish_blocks = (1..=height)
            .filter(|h| {
                chain.hash_at(*h).and_then(|x| chain.header(&x)).is_some_and(|hd| Some(hd.miner) == selfish_miner)
            })
            .count();
        for f in late {
            self.fault(&f);
        }
        let s = &self.stats;
        let summary = json!({
            "seed": self.cfg.seed,
            "mainnet_ramp": self.cfg.mainnet_ramp,
            "honest_nodes": self.cfg.honest,
            "selfish_share_ppm": self.cfg.selfish_ppm,
            "height": height,
            "simulated_days": elapsed / 86_400,
            "mean_block_time_ms": mean_ms,
            "difficulty_bit_units_range": [s.min_l, s.max_l],
            "blocks_found": s.found,
            "blocks_published": s.published,
            "side_chain_blocks_seen": s.side_blocks,
            "orphans_seen": s.orphans,
            "reorganisations": s.reorgs,
            "deepest_reorganisation": s.max_reorg,
            "invalid_blocks_published": s.invalid_published,
            "invalid_block_rejections": s.invalid_rejected,
            "invalid_blocks_bad_training": s.bad_training_published,
            "transactions_sent": s.txs_sent,
            "transactions_confirmed": confirmed,
            "share_rounds_paid": s.share_rounds,
            "partitions": s.partitions,
            "hash_rate_shocks": s.shocks,
            "draw_chi_square": chi2,
            "selfish_best_chain_blocks_ppm": u64::try_from(selfish_blocks).unwrap_or(0) * 1_000_000 / height.max(1),
            "faults": self.faults.len(),
            "wall_seconds": started.elapsed().as_secs(),
        });
        Ok(Report { summary, faults: self.faults })
    }
}

/// Runs a scenario.
pub fn run(cfg: Config) -> anyhow::Result<Report> {
    Sim::new(cfg)?.run()
}
