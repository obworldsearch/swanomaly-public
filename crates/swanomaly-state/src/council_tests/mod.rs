//! What the Table Council signs, driven through consensus (ADR 0174). This module is the harness; each rule has its tests, and the
//! invariant it keeps, in its own file.

mod key_rotation;
mod last_table;
mod new_tables;
mod training_only;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use proptest::prelude::*;

use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_primitives::Network;
use swanomaly_primitives::address::protocol_accounts::TABLE_COUNCIL;
use swanomaly_primitives::catalog::CATALOG;
use swanomaly_primitives::params::{BIT_UNIT, CYGNETS_PER_SWNM, L_MIN, REGISTRY_ACTIVATION_DELAY};
use swanomaly_primitives::state::{ScheduledChange, TokenomicsParams};
use swanomaly_primitives::transaction::{
    KeySignature, MultisigPolicy, RegistryAction, SignedTransaction, TableEntry, Transaction, TxKind,
};

use crate::error::TxError;
use crate::exec::{self, TxContext, protocol};
use crate::genesis::{self, Genesis, GenesisConfig, TrainingGenesis};
use crate::store::{Overlay, StateKey};

const CHAIN: u32 = 3;
const CODES: [&str; 5] = ["SWX-01", "FIN-01", "PHY-12", "ATM-03", "ATM-04"];

/// Above the minimum fee of every transaction signed here, so that each is signed once.
const FEE: u64 = 1_000_000;

fn founders() -> &'static [KeyPair; 3] {
    static KEYS: LazyLock<[KeyPair; 3]> = LazyLock::new(|| [1u8, 2, 3].map(|i| KeyPair::from_secret(&[i; 32])));
    &KEYS
}

fn entry(code: &str) -> TableEntry {
    CATALOG.iter().find(|r| r.code == code).unwrap().genesis_entry(8 * BIT_UNIT, 40 * BIT_UNIT).unwrap()
}

/// A devnet genesis with one table per weight (a weight of 0 is a training-only table).
fn genesis_with(weights: &[u32]) -> Genesis {
    let policy = MultisigPolicy::ed25519(2, &founders().each_ref().map(KeyPair::public_key), vec![]);
    genesis::build(&GenesisConfig {
        network: Network::Devnet,
        timestamp: 1_800_000_000,
        bitcoin_block_hash: [0xB7; 32],
        initial_difficulty_bits: L_MIN,
        tables: weights.iter().zip(CODES).map(|(w, code)| TableEntry { base_weight: *w, ..entry(code) }).collect(),
        dev_fund_policy: policy.clone(),
        table_council_policy: policy,
        allocations: Vec::new(),
        tokenomics: TokenomicsParams::brief_defaults(Network::Devnet),
        devnet_faucet: Vec::new(),
        training: TrainingGenesis::default(),
        founder_payout: None,
    })
    .unwrap()
}

/// One thing the Council signs. `t` picks a table (modulo the registry).
#[derive(Debug, Clone, Copy)]
enum Op {
    Deprecate { t: usize, emergency: bool },
    Reweight { t: usize, weight: u32, late: u64 },
    Retire { t: usize },
    Add { t: usize },
    Upgrade { t: usize },
    Sponsor { t: usize },
}

/// The registry as the block transition drives it, without mining: transactions of block `height`, then at the end of a block the
/// changes scheduled for the next one (`transition::run`).
struct Chain<'a> {
    view: Overlay<'a>,
    genesis_entries: BTreeMap<u32, TableEntry>,
    ids: Vec<u32>,
    height: u64,
    pending: BTreeSet<u64>,
    nonce: u64,
    /// What must hold after every block in which something changed.
    invariant: fn(&Chain<'a>),
}

impl<'a> Chain<'a> {
    fn new(g: &'a Genesis, invariant: fn(&Chain<'a>)) -> Chain<'a> {
        let mut view = Overlay::new(&g.store);
        view.credit(&protocol(TABLE_COUNCIL), 1_000 * CYGNETS_PER_SWNM).unwrap();
        let genesis_entries: BTreeMap<u32, TableEntry> =
            view.tables().unwrap().into_iter().map(|t| (t.entry.table_id, t.entry)).collect();
        let ids = genesis_entries.keys().copied().collect();
        Chain { view, genesis_entries, ids, height: 1, pending: BTreeSet::new(), nonce: 0, invariant }
    }

    fn id(&self, t: usize) -> u32 {
        self.ids[t % self.ids.len()]
    }

    /// The position of the first table of weight 0 in the genesis.
    fn weightless(&self) -> usize {
        self.ids.iter().position(|id| self.genesis_entries[id].base_weight == 0).unwrap()
    }

    fn sign(&self, kind: TxKind) -> SignedTransaction {
        let [a, b, _] = founders();
        let tx = Transaction { chain_id: CHAIN, sender: protocol(TABLE_COUNCIL), nonce: self.nonce, fee: FEE, kind };
        let id = tx.id().unwrap();
        let signatures = [(0, a), (1, b)].map(|(i, k)| KeySignature::ed25519(i, k.public_key(), k.sign(&id))).to_vec();
        SignedTransaction { tx, signatures }
    }

    /// Signs `op` for the block at the current height and applies it if consensus accepts it.
    fn send(&mut self, op: Op) -> Result<(), TxError> {
        let delayed = self.height + REGISTRY_ACTIVATION_DELAY;
        let registry = |action| TxKind::RegistryUpdate { action };
        let (kind, due) = match op {
            Op::Deprecate { t, emergency } => (
                registry(RegistryAction::Deprecate { table_id: self.id(t), emergency }),
                (!emergency).then_some(delayed),
            ),
            Op::Reweight { t, weight, late } => (
                registry(RegistryAction::Reweight {
                    table_id: self.id(t),
                    base_weight: weight,
                    activation_height: delayed + late,
                }),
                Some(delayed + late),
            ),
            Op::Retire { t } => (registry(RegistryAction::Retire { table_id: self.id(t) }), None),
            Op::Add { t } => {
                let code = ["ATM-11", "FIN-01"][t % 2];
                (registry(RegistryAction::Add(TableEntry { activation_height: delayed, ..entry(code) })), Some(delayed))
            }
            Op::Upgrade { t } => {
                let current = self.view.table(self.id(t)).unwrap().unwrap().entry;
                let upgraded = TableEntry { version: current.version + 1, activation_height: delayed, ..current };
                (registry(RegistryAction::Upgrade(upgraded)), Some(delayed))
            }
            Op::Sponsor { t } => (
                TxKind::SponsorTable { table_id: self.id(t), amount: 288_000_000, duration_blocks: 720 },
                Some(self.height + 1 + 720),
            ),
        };
        let stx = self.sign(kind);
        let checkpoint = self.view.checkpoint();
        match exec::apply(&mut self.view, &TxContext { chain_id: CHAIN, height: self.height }, &stx) {
            Ok(_) => {
                self.nonce += 1;
                self.pending.extend(due);
                Ok(())
            }
            Err(e) => {
                self.view.rollback(checkpoint);
                Err(e)
            }
        }
    }

    /// Moves to block `to`, applying every change due on the way and checking the invariant after each.
    fn advance(&mut self, to: u64) {
        while let Some(at) = self.pending.first().copied().filter(|at| *at <= to) {
            self.pending.remove(&at);
            for change in self.view.schedule(at).unwrap() {
                match change {
                    ScheduledChange::Registry(action) => {
                        exec::apply_scheduled_registry(&mut self.view, &action).unwrap();
                    }
                    ScheduledChange::SponsorshipEnd { id } => exec::end_sponsorship(&mut self.view, &id).unwrap(),
                }
            }
            self.view.delete(StateKey::schedule(at));
            self.height = at;
            (self.invariant)(self);
        }
        self.height = self.height.max(to);
    }

    /// The tables that can be drawn.
    fn drawable(&self) -> Vec<u32> {
        self.view.draw_candidates().unwrap().into_iter().filter(|c| c.weight > 0).map(|c| c.table_id).collect()
    }

    /// Signs a random sequence, `gap` blocks apart, then lets everything pending fall due.
    fn run(&mut self, steps: Vec<(u64, Op)>) {
        for (gap, op) in steps {
            let to = self.height + gap;
            self.advance(to);
            let _ = self.send(op);
            (self.invariant)(self);
        }
        self.advance(u64::MAX / 2);
        (self.invariant)(self);
    }
}

fn op() -> impl Strategy<Value = Op> {
    let t = 0..5usize;
    prop_oneof![
        6 => (t.clone(), any::<bool>()).prop_map(|(t, emergency)| Op::Deprecate { t, emergency }),
        3 => (t.clone(), prop_oneof![Just(0u32), Just(1), 1..1_000u32, Just(u32::MAX)], 0..3u64)
            .prop_map(|(t, weight, late)| Op::Reweight { t, weight, late }),
        1 => t.clone().prop_map(|t| Op::Retire { t }),
        1 => t.clone().prop_map(|t| Op::Add { t }),
        1 => t.clone().prop_map(|t| Op::Upgrade { t }),
        1 => t.prop_map(|t| Op::Sponsor { t }),
    ]
}

/// Blocks between two signatures: mostly the same block or a few later, sometimes about one activation delay, so that new
/// transactions meet changes that are pending or just activated.
fn gap() -> impl Strategy<Value = u64> {
    prop_oneof![4 => Just(0u64), 3 => 1..3u64, 2 => (REGISTRY_ACTIVATION_DELAY - 3)..(REGISTRY_ACTIVATION_DELAY + 3)]
}

fn sequence() -> impl Strategy<Value = Vec<(u64, Op)>> {
    prop::collection::vec((gap(), op()), 1..40)
}

fn weights() -> impl Strategy<Value = Vec<u32>> {
    prop::collection::vec(prop_oneof![5 => 1..200u32, 1 => Just(0u32)], 1..=5)
        .prop_filter("a genesis that can produce", |w| w.iter().any(|w| *w > 0))
}

/// Sequences tried: 64 keeps the debug run short (signature checks are slow without optimisation); `COUNCIL_CASES` asks for more.
fn cases() -> u32 {
    std::env::var("COUNCIL_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64)
}
