//! Differential corpus for the executable specification (§21.4, ADR 0015, ADR 0139).
//!
//! Builds random block sequences on the devnet genesis with the node's own chain code: every transaction kind, share rounds
//! (paid shares are self-contained and replayed), registry changes, varying block times. Some candidates are mutated into
//! invalid blocks (a lying trace digest, a score below the threshold, a share of another round, a false share, a list over the
//! cap...). Each step records the block bytes and the node's verdict (new state root, or the error code). `spec-exec` replays the
//! file and must agree.
//!
//! The 12 reference simulators are replaced by a stand-in engine ([`StandIn`]) so thousands of blocks are produced in seconds.
//! It is defined here and, identically, in `spec-exec/swanomaly_spec/replay.py`: the trace digest is
//! `trace_digest(seed)`, the block threshold is met when `seed[0] >= 16` and the share threshold when `seed[0] >= 8`. It lives
//! in this binary only, never in a consensus code path of the node.
//!
//! Usage: `spec-vectors <seed> <blocks> <output.json>`

use std::collections::BTreeMap;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde_json::{Value, json};

use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_block, ticket_wins_share, trace_digest};
use swanomaly_consensus::rules::{minimum_fee, select_paid_shares};
use swanomaly_crypto::auth::HybridKeyPair;
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_node::devnet::DevnetKeys;
use swanomaly_node::genesis_file::GenesisFile;
use swanomaly_primitives::address::protocol_accounts::{DEV_FUND, DEV_FUND_VESTING, TABLE_COUNCIL};
use swanomaly_primitives::block::{Block, BlockBody, BlockHeader, ShareLeaf, Template, share_root, tx_root};
use swanomaly_primitives::hash::{Hash, encode, tagged_hash};
use swanomaly_primitives::params::{BIT_UNIT, CYGNETS_PER_SWNM, MAX_PAID_SHARES, REGISTRY_ACTIVATION_DELAY};
use swanomaly_primitives::transaction::{
    AuthSig, KeySignature, MultisigPolicy, RegistryAction, SignedTransaction, Transaction, TxKind, key_rotation_message,
};
use swanomaly_primitives::{Address, Network};
use swanomaly_state::error::{BlockError, TxError};
use swanomaly_state::genesis;
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};
use swanomaly_state::train::{ModelTrainer, StandInTrainer, TrainError, TrainRequest, Trained};
use swanomaly_state::transition::{self, Assembled, ChainView, TemplateRequest};
use swanomaly_state::{Overlay, Store};

const CHAIN: u32 = 3;
const SWNM: u64 = CYGNETS_PER_SWNM;
/// The stand-in meets the block threshold when the first seed byte is at least this.
const BLOCK_MIN_BYTE: u8 = 16;
/// The stand-in meets the share threshold when the first seed byte is at least this (a share is easier than a block).
const SHARE_MIN_BYTE: u8 = 8;

/// Stand-in for the table engines (see the module comment): deterministic, hash-fast, and with a score that misses the
/// thresholds on a known fraction of seeds, so the replay's "score below the threshold" rule is exercised.
#[derive(Debug, Clone, Copy, Default)]
struct StandIn;

impl AttemptReplay for StandIn {
    fn replay(
        &self,
        _table_id: u32,
        _table_version: u32,
        seed: &Hash,
        _rarity_bits: i64,
    ) -> Result<Replayed, ReplayError> {
        Ok(Replayed {
            trace_digest: trace_digest(seed),
            wins_block: seed[0] >= BLOCK_MIN_BYTE,
            wins_share: seed[0] >= SHARE_MIN_BYTE,
        })
    }
}

/// The stand-in trainer of the corpus (`swanomaly_state::train::StandInTrainer`, defined identically in `spec-exec/swanomaly_spec/train.py`) that
/// also writes down what it was asked and what it answered, so the specification can check the inputs the chain derived (the seeds, the
/// weights, the parameters) against its own and the outputs against its own trainer.
#[derive(Default)]
struct Recording {
    /// Every call of the block, in order: the drawn table's step, then those of the training-only tables (ADR 0172).
    calls: std::sync::Mutex<Vec<Value>>,
}

impl Recording {
    fn clear(&self) {
        if let Ok(mut calls) = self.calls.lock() {
            calls.clear();
        }
    }

    fn take(&self) -> Value {
        Value::Array(self.calls.lock().map_or_else(|_| Vec::new(), |mut calls| std::mem::take(&mut *calls)))
    }
}

impl ModelTrainer for Recording {
    fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        let out = StandInTrainer.train(r)?;
        let seeds = |s: &[Hash]| s.iter().map(hex::encode).collect::<Vec<_>>();
        let transcript = json!({
            "table_id": r.table_id,
            "task_version": r.task_version,
            "dim": r.dim,
            "hidden": r.hidden,
            "params": {"k": r.params.k, "h": r.params.h, "lr_q16": r.params.lr_q16, "clip": r.params.clip, "baseline_q16": r.params.baseline_q16},
            "weights": r.weights,
            "train_seeds": seeds(r.train_seeds),
            "heldout_seeds": seeds(r.heldout_seeds),
            "new_weights": out.weights,
            "score_num": out.heldout.score_num.to_string(),
            "baseline_num": out.heldout.baseline_num.to_string(),
            "n": out.heldout.n,
            "data_hash": r.data_hash.map(hex::encode),
        });
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(transcript);
        }
        Ok(out)
    }
}

fn tx_code(e: &TxError) -> String {
    let s = match e {
        TxError::WrongChain => "wrong_chain",
        TxError::FeeTooLow => "fee_too_low",
        TxError::BadNonce => "bad_nonce",
        TxError::InsufficientFunds => "insufficient_funds",
        TxError::Unauthorised => "unauthorised",
        TxError::InvalidSignature => "invalid_signature",
        TxError::MemoTooLong => "memo_too_long",
        TxError::InvalidPolicy => "invalid_policy",
        TxError::WrongSender => "wrong_sender",
        TxError::UnknownTable => "unknown_table",
        TxError::TrainingOnlyTable => "training_only_table",
        TxError::InvalidRegistryAction => "invalid_registry_action",
        TxError::ActivationTooEarly => "activation_too_early",
        TxError::Consensus(c) => return format!("consensus:{}", snake(&format!("{c:?}"))),
        TxError::Overflow => "overflow",
        TxError::State(_) => "state",
    };
    s.into()
}

fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn block_code(e: &BlockError) -> String {
    match e {
        BlockError::Encoding => "encoding".into(),
        BlockError::Parent => "parent".into(),
        BlockError::Timestamp(_) => "timestamp".into(),
        BlockError::Header(f) => format!("header:{f}"),
        BlockError::Transaction { index, error } => format!("transaction:{index}:{}", tx_code(error)),
        BlockError::TxRoot => "tx_root".into(),
        BlockError::Shares(_) => "shares".into(),
        BlockError::StateRoot => "state_root".into(),
        BlockError::Ticket => "ticket".into(),
        BlockError::Replay(_) => "replay".into(),
        BlockError::Train(_) => "train".into(),
        BlockError::State(_) => "state".into(),
    }
}

fn sign(tx: Transaction, signers: &[(u8, &KeyPair)]) -> SignedTransaction {
    let id = tx.id().unwrap_or_default();
    SignedTransaction {
        tx,
        signatures: signers.iter().map(|(i, k)| KeySignature::ed25519(*i, k.public_key(), k.sign(&id))).collect(),
    }
}

/// A signer of a transaction: an Ed25519 key, or an account's hybrid key (ADR 0134).
enum Who<'a> {
    Ed(&'a KeyPair),
    Hybrid(&'a HybridKeyPair),
}

fn sign_any(tx: Transaction, signers: &[(u8, Who<'_>)]) -> SignedTransaction {
    let id = tx.id().unwrap_or_default();
    let signatures = signers
        .iter()
        .map(|(i, who)| match who {
            Who::Ed(k) => KeySignature::ed25519(*i, k.public_key(), k.sign(&id)),
            Who::Hybrid(h) => KeySignature {
                key_index: *i,
                key: h.public_key(),
                signature: h.sign_deterministic(&id).unwrap_or_else(|_| unreachable!()),
            },
        })
        .collect();
    SignedTransaction { tx, signatures }
}

fn build_any(sender: Address, nonce: u64, kind: TxKind, signers: &[(u8, Who<'_>)]) -> SignedTransaction {
    let draft = sign_any(Transaction { chain_id: CHAIN, sender, nonce, fee: 0, kind: kind.clone() }, signers);
    let fee = minimum_fee(encode(&draft).map_or(0, |b| b.len()));
    sign_any(Transaction { chain_id: CHAIN, sender, nonce, fee, kind }, signers)
}

fn build(sender: Address, nonce: u64, kind: TxKind, signers: &[(u8, &KeyPair)]) -> SignedTransaction {
    let draft = sign(Transaction { chain_id: CHAIN, sender, nonce, fee: 0, kind: kind.clone() }, signers);
    let fee = minimum_fee(encode(&draft).map_or(0, |b| b.len()));
    sign(Transaction { chain_id: CHAIN, sender, nonce, fee, kind }, signers)
}

/// The nonce of the `i`-th attempt of a search on `template_hash`, derived from a domain label (deterministic corpus).
fn nonce_at(domain: &str, template_hash: &Hash, i: u64) -> [u8; 32] {
    tagged_hash(domain, &[&template_hash[..], &i.to_le_bytes()].concat())
}

/// What the corpus holds for one candidate: block bytes, a label, and the node's clock.
struct Candidate {
    raw: Vec<u8>,
    label: &'static str,
    clock: u64,
}

struct Sim {
    keys: DevnetKeys,
    store: Store,
    headers: Vec<BlockHeader>,
    hashes: Vec<Hash>,
    genesis_hash: Hash,
    rng: StdRng,
    users: Vec<KeyPair>,
    multisig: Option<(KeyPair, Vec<KeyPair>)>,
    /// The account that converts to a hybrid key: 0 not started, 1 policy created, 2 converted (ADR 0134).
    hybrid_stage: u8,
    steps: Vec<Value>,
    stats: BTreeMap<String, u32>,
    trainer: Recording,
    /// First height of the release of the unlocked vesting founder coins (ADR 0158); `u64::MAX` for the devnet rules.
    founder_release_from: u64,
    /// Stall relief and half-life of the rules the corpus runs under (ADR 0151, 0153, 0165): the devnet's (never active) or the mainnet's.
    stall_relief_from: u64,
    stall_relief_scale: u64,
    asert_half_life: i64,
    /// The three tables of a `council` corpus (ADR 0174): the Council signs away all of them.
    council: Option<[u32; 3]>,
}

impl Sim {
    fn view<T>(&self, f: impl FnOnce(&ChainView<'_>) -> T) -> T {
        let ancestors: Vec<Hash> = self.hashes.iter().rev().take(6).copied().collect();
        let timestamps: Vec<u64> = self.headers.iter().rev().take(11).map(|h| h.timestamp).collect();
        let parent = self.headers.last().unwrap_or_else(|| unreachable!());
        let tip_height = parent.height;
        f(&ChainView {
            chain_id: CHAIN,
            genesis_hash: self.genesis_hash,
            parent,
            parent_hash: *self.hashes.last().unwrap_or(&self.genesis_hash),
            ancestors: &ancestors,
            timestamps: &timestamps,
            heldout_anchor: tip_height
                .checked_sub(719)
                .and_then(|lag| self.hashes.get(usize::try_from(lag).unwrap_or(usize::MAX)).copied()),
            stall_relief_from: self.stall_relief_from,
            stall_relief_scale: self.stall_relief_scale,
            open_lottery_from: u64::MAX,
            asert_half_life: self.asert_half_life,
            founder_release_from: self.founder_release_from,
        })
    }

    fn tip(&self) -> &BlockHeader {
        self.headers.last().unwrap_or_else(|| unreachable!())
    }

    fn account(&self, a: &Address) -> swanomaly_primitives::state::Account {
        Overlay::new(&self.store).account(a).unwrap_or_default()
    }

    /// Random transactions for the next block, some of them invalid (templates drop those).
    #[allow(clippy::too_many_lines, reason = "one weighted branch per transaction kind, kept side by side")]
    fn transactions(&mut self) -> Vec<SignedTransaction> {
        let h = self.tip().height + 1;
        let mut txs = Vec::new();
        let n = self.rng.random_range(0..5usize);
        let mut nonces: BTreeMap<Address, u64> = BTreeMap::new();
        let mut next_nonce = |sim: &Sim, a: Address| -> u64 {
            let e = nonces.entry(a).or_insert_with(|| sim.account(&a).nonce);
            *e += 1;
            *e - 1
        };
        for _ in 0..n {
            let choice = self.rng.random_range(0..100u32);
            let user = self.rng.random_range(0..self.users.len());
            let to = self.users[self.rng.random_range(0..self.users.len())].address();
            if choice < 30 {
                let f = &self.keys.faucet;
                let amount = self.rng.random_range(1..40u64) * SWNM;
                let nonce = next_nonce(self, f.address());
                txs.push(build(f.address(), nonce, TxKind::Transfer { to, amount, memo: vec![7; 8] }, &[(0, f)]));
            } else if choice < 55 {
                let k = &self.users[user];
                let amount = self.rng.random_range(1..60u64) * SWNM / 10;
                let nonce = next_nonce(self, k.address());
                txs.push(build(k.address(), nonce, TxKind::Transfer { to, amount, memo: vec![] }, &[(0, k)]));
            } else if choice < 62 {
                let k = &self.users[user];
                // 1099 is the table the governance generator adds, half of the time with weight 0 (ADR 0127).
                let table_id = [1011u32, 2003, 8005, 23_010, 1099][self.rng.random_range(0..5usize)];
                let amount = self.rng.random_range(3..12u64) * SWNM;
                let duration = self.rng.random_range(720..2_000u32);
                let nonce = next_nonce(self, k.address());
                txs.push(build(
                    k.address(),
                    nonce,
                    TxKind::SponsorTable { table_id, amount, duration_blocks: duration },
                    &[(0, k)],
                ));
            } else if choice < 66 && self.multisig.is_none() {
                let owner = KeyPair::from_secret(&[0x51; 32]);
                let cosigners = vec![KeyPair::from_secret(&[0x52; 32]), KeyPair::from_secret(&[0x53; 32])];
                let policy = MultisigPolicy::ed25519(
                    2,
                    &[owner.public_key(), cosigners[0].public_key(), cosigners[1].public_key()],
                    vec![0],
                );
                let f = &self.keys.faucet;
                let nonce = next_nonce(self, f.address());
                txs.push(build(
                    f.address(),
                    nonce,
                    TxKind::Transfer { to: owner.address(), amount: 50 * SWNM, memo: vec![] },
                    &[(0, f)],
                ));
                txs.push(build(
                    owner.address(),
                    0,
                    TxKind::MultisigCreate { policy },
                    &[(0, &owner), (2, &cosigners[1])],
                ));
                self.multisig = Some((owner, cosigners));
            } else if choice < 72 {
                if let Some((owner, cos)) = &self.multisig
                    && self.rng.random_bool(0.2)
                {
                    // Drop the required key: later transfers signed by the two cosigners become valid.
                    let policy = MultisigPolicy::ed25519(
                        2,
                        &[owner.public_key(), cos[0].public_key(), cos[1].public_key()],
                        vec![],
                    );
                    let nonce = next_nonce(self, owner.address());
                    txs.push(build(
                        owner.address(),
                        nonce,
                        TxKind::MultisigUpdate { policy },
                        &[(0, owner), (1, &cos[0])],
                    ));
                } else if let Some((owner, cos)) = &self.multisig {
                    let nonce = next_nonce(self, owner.address());
                    let signers: Vec<(u8, &KeyPair)> = if self.rng.random_bool(0.8) {
                        vec![(0, owner), (1, &cos[0])]
                    } else {
                        vec![(1, &cos[0]), (2, &cos[1])]
                    };
                    txs.push(build(
                        owner.address(),
                        nonce,
                        TxKind::Transfer { to, amount: SWNM, memo: vec![1] },
                        &signers,
                    ));
                }
            } else if choice < 77 {
                // ADR 0087: the operations account matures after 720 blocks, so the faucet funds
                // the council too; the vesting account may only sponsor tables.
                let f = &self.keys.founders;
                let council = Address::protocol_account(TABLE_COUNCIL);
                match self.rng.random_range(0..4u32) {
                    0 => {
                        let dev = Address::protocol_account(DEV_FUND);
                        let nonce = next_nonce(self, dev);
                        let kind = TxKind::Transfer { to: council, amount: SWNM / 4, memo: vec![] };
                        txs.push(build(dev, nonce, kind, &[(1, &f[1]), (2, &f[2])]));
                    }
                    1 => {
                        let faucet = &self.keys.faucet;
                        let nonce = next_nonce(self, faucet.address());
                        let kind = TxKind::Transfer { to: council, amount: SWNM / 4, memo: vec![] };
                        txs.push(build(faucet.address(), nonce, kind, &[(0, faucet)]));
                    }
                    2 => {
                        let vesting = Address::protocol_account(DEV_FUND_VESTING);
                        let nonce = next_nonce(self, vesting);
                        let kind = TxKind::SponsorTable { table_id: 1011, amount: 28_800_000, duration_blocks: 720 };
                        txs.push(build(vesting, nonce, kind, &[(0, &f[0]), (1, &f[1])]));
                    }
                    _ => {
                        let vesting = Address::protocol_account(DEV_FUND_VESTING);
                        let nonce = next_nonce(self, vesting);
                        let kind = TxKind::Transfer { to: council, amount: 1_000, memo: vec![] };
                        txs.push(build(vesting, nonce, kind, &[(0, &f[0]), (1, &f[1])]));
                    }
                }
            } else {
                let council = Address::protocol_account(TABLE_COUNCIL);
                let nonce = next_nonce(self, council);
                if let Some(kind) = self.governance(h) {
                    let f = &self.keys.founders;
                    txs.push(build(council, nonce, kind, &[(0, &f[0]), (2, &f[2])]));
                }
            }
        }
        self.hybrid_account(&mut txs, &mut next_nonce);
        self.founder_rotation(&mut txs, &mut next_nonce);
        txs
    }

    /// Replacements of a founder policy (ADR 0176), valid and not: the founder's three keys stay at indexes 0 to 2, so the other
    /// transactions of the corpus keep signing.
    fn founder_rotation(
        &mut self,
        txs: &mut Vec<SignedTransaction>,
        next_nonce: &mut impl FnMut(&Sim, Address) -> u64,
    ) {
        if self.council.is_some() || !self.rng.random_bool(0.08) {
            return;
        }
        let account = [TABLE_COUNCIL, DEV_FUND, DEV_FUND_VESTING][self.rng.random_range(0..3usize)];
        let choice = self.rng.random_range(0..9u32);
        let f = &self.keys.founders;
        let extra = KeyPair::from_secret(&[0x71; 32]);
        let mut sender = Address::protocol_account(account);
        let mut members: Vec<&KeyPair> = vec![&f[0], &f[1], &f[2]];
        let mut threshold = 2;
        match choice {
            0 => members.push(&extra),
            2 => threshold = 1,
            3 => threshold = 3,
            _ => {}
        }
        if choice == 7 {
            sender = self.users[0].address();
        }
        let keys: Vec<[u8; 32]> = members.iter().map(|k| k.public_key()).collect();
        let policy = MultisigPolicy::ed25519(threshold, &keys, vec![]);
        let nonce = next_nonce(self, sender);
        // A proof for the next nonce is a proof of another replacement.
        let proved = nonce + u64::from(choice == 4);
        let message = key_rotation_message(CHAIN, &sender, proved, &policy).unwrap_or_default();
        let mut proofs: Vec<AuthSig> = members.iter().map(|k| AuthSig::Ed25519(k.sign(&message))).collect();
        if choice == 5 {
            proofs.pop();
        }
        let kind =
            if choice == 6 { TxKind::MultisigUpdate { policy } } else { TxKind::MultisigRotate { policy, proofs } };
        let signers: Vec<(u8, &KeyPair)> =
            if choice == 7 { vec![(0, &self.users[0])] } else { vec![(0, &f[0]), (1, &f[1])] };
        txs.push(build(sender, nonce, kind, &signers));
    }

    /// One account converts from Ed25519 to a hybrid key without changing its address (ADR 0134), then
    /// pays with the hybrid key; sometimes the old key alone tries to pay (the node refuses it).
    fn hybrid_account(&mut self, txs: &mut Vec<SignedTransaction>, next_nonce: &mut impl FnMut(&Sim, Address) -> u64) {
        let own = KeyPair::from_secret(&[0x61; 32]);
        let hy = HybridKeyPair::from_ed25519_seed(&[0x61; 32]);
        let to = self.users[self.rng.random_range(0..self.users.len())].address();
        let own_key = swanomaly_primitives::transaction::AuthKey::Ed25519(own.public_key());
        match self.hybrid_stage {
            0 if self.rng.random_bool(0.08) => {
                let f = &self.keys.faucet;
                let nonce = next_nonce(self, f.address());
                txs.push(build(
                    f.address(),
                    nonce,
                    TxKind::Transfer { to: own.address(), amount: 60 * SWNM, memo: vec![] },
                    &[(0, f)],
                ));
                let policy = MultisigPolicy { threshold: 2, keys: vec![own_key, hy.public_key()], required: vec![] };
                txs.push(build_any(
                    own.address(),
                    0,
                    TxKind::MultisigCreate { policy },
                    &[(0, Who::Ed(&own)), (1, Who::Hybrid(&hy))],
                ));
                self.hybrid_stage = 1;
            }
            1 if self.account(&own.address()).multisig.is_some() => {
                let policy = MultisigPolicy { threshold: 1, keys: vec![hy.public_key()], required: vec![] };
                let nonce = next_nonce(self, own.address());
                txs.push(build_any(
                    own.address(),
                    nonce,
                    TxKind::MultisigUpdate { policy },
                    &[(0, Who::Ed(&own)), (1, Who::Hybrid(&hy))],
                ));
                self.hybrid_stage = 2;
            }
            2 if self.rng.random_bool(0.5) => {
                let nonce = next_nonce(self, own.address());
                let kind = TxKind::Transfer { to, amount: SWNM / 10, memo: vec![2] };
                if self.rng.random_bool(0.2) {
                    // The old key alone: refused once the policy holds the hybrid key.
                    txs.push(build(own.address(), nonce, kind, &[(0, &own)]));
                } else {
                    txs.push(build_any(own.address(), nonce, kind, &[(0, Who::Hybrid(&hy))]));
                }
            }
            _ => {}
        }
    }

    fn governance(&mut self, h: u64) -> Option<TxKind> {
        if let Some(tables) = self.council {
            // Delayed deprecations first, so that all three are pending at once and the activations meet the last table; emergency ones later.
            let table_id = tables[self.rng.random_range(0..3usize)];
            return Some(TxKind::RegistryUpdate {
                action: RegistryAction::Deprecate { table_id, emergency: h > 2_200 },
            });
        }
        let table = [1001u32, 2005, 5003, 12_007, 29_001][self.rng.random_range(0..5usize)];
        let action = match self.rng.random_range(0..10u32) {
            9 => {
                let row = swanomaly_primitives::catalog::CATALOG
                    .iter()
                    .find(|r| r.table_code().is_ok_and(|c| c.table_id() == table))?;
                let mut e = row.genesis_entry(8 * BIT_UNIT, 48 * BIT_UNIT).ok()?;
                e.version = self.rng.random_range(1..4u32);
                e.activation_height = h + REGISTRY_ACTIVATION_DELAY + self.rng.random_range(0..2u64);
                RegistryAction::Upgrade(e)
            }
            0 => RegistryAction::Reweight {
                table_id: table,
                base_weight: 80,
                activation_height: h + REGISTRY_ACTIVATION_DELAY,
            },
            1 => RegistryAction::Reweight { table_id: table, base_weight: 80, activation_height: h + 5 },
            2 => RegistryAction::Deprecate { table_id: table, emergency: true },
            3 => RegistryAction::Retire { table_id: table },
            4 => RegistryAction::Reweight {
                table_id: table,
                base_weight: 0,
                activation_height: h + REGISTRY_ACTIVATION_DELAY,
            },
            5 => {
                let mut e =
                    swanomaly_primitives::catalog::CATALOG[0].genesis_entry(8 * BIT_UNIT, 40 * BIT_UNIT).ok()?;
                e.table_id = 1099;
                e.code = *b"ATM-99";
                if self.rng.random_range(0..2u32) == 0 {
                    e.base_weight = 0; // a training-only table (ADR 0127)
                }
                e.activation_height = h + REGISTRY_ACTIVATION_DELAY + self.rng.random_range(0..3u64);
                RegistryAction::Add(e)
            }
            _ => RegistryAction::Deprecate { table_id: table, emergency: false },
        };
        Some(TxKind::RegistryUpdate { action })
    }

    /// Finds the first attempt `i` of a search on `template_hash` that `accept` takes: (nonce, trace digest).
    fn search(domain: &str, template_hash: &Hash, accept: impl Fn(&Hash, &Hash) -> bool) -> ([u8; 32], Hash) {
        let engine = StandIn;
        for i in 0u64.. {
            let nonce = nonce_at(domain, template_hash, i);
            let seed = attempt_seed(template_hash, &nonce);
            let replayed = engine.replay(0, 0, &seed, 0).unwrap_or_else(|_| unreachable!());
            if accept(&seed, &replayed.trace_digest) {
                return (nonce, replayed.trace_digest);
            }
        }
        unreachable!()
    }

    /// A share of the round whose block has template `round`: the template differs in time, roots and miner only.
    fn share(&mut self, round: &Template, miner: Address) -> ShareLeaf {
        let template = Template {
            timestamp: round.timestamp.saturating_sub(self.rng.random_range(0..400u64)),
            tx_root: self.rng.random(),
            state_root: self.rng.random(),
            miner,
            ..round.clone()
        };
        let th = template.hash().unwrap_or_default();
        let (l, b) = (template.difficulty_bits, template.rarity_bits);
        let (nonce, d) = Sim::search("spec-vectors/share-nonce", &th, |seed, d| {
            seed[0] >= SHARE_MIN_BYTE && ticket_wins_share(&ticket(d, &th), l, b)
        });
        ShareLeaf { template, nonce, trace_digest: d, ticket: ticket(&d, &th) }
    }

    /// `count` shares of the round `round`, sorted, unique and capped as the block builder keeps them.
    fn shares_of(&mut self, round: &Template, count: usize) -> Vec<ShareLeaf> {
        let leaves = (0..count)
            .map(|_| {
                let miner = self.users[self.rng.random_range(0..self.users.len())].address();
                self.share(round, miner)
            })
            .collect();
        select_paid_shares(leaves)
    }

    /// Paid shares for the block whose template is `round` (ADR 0177: a block lists the shares of its own round): usually none,
    /// sometimes more than the cap so the lowest 128 tickets are kept.
    fn honest_shares(&mut self, round: &Template) -> Vec<ShareLeaf> {
        if self.rng.random_bool(0.6) {
            return Vec::new();
        }
        let count = if self.rng.random_bool(0.04) { MAX_PAID_SHARES + 12 } else { self.rng.random_range(1..8usize) };
        self.shares_of(round, count)
    }

    /// Seals an assembled template with the stand-in engine. `losing` finds an attempt whose ticket misses the target instead.
    fn seal(a: &Assembled, payouts: Vec<ShareLeaf>, losing: bool) -> Block {
        let t = &a.template;
        let th = t.hash().unwrap_or_default();
        let (nonce, d) = Sim::search("spec-vectors/nonce", &th, |seed, d| {
            if losing {
                !ticket_wins_block(&ticket(d, &th), t.difficulty_bits, t.rarity_bits)
            } else {
                seed[0] >= BLOCK_MIN_BYTE && ticket_wins_block(&ticket(d, &th), t.difficulty_bits, t.rarity_bits)
            }
        });
        let header = t.clone().into_header(d, nonce);
        Block { header, body: BlockBody { transactions: a.executed.transactions.clone(), share_payouts: payouts } }
    }

    /// Finds a new winning attempt for a block whose header was edited (the ticket binds the template).
    fn reseal(b: &mut Block) {
        let th = b.header.template().hash().unwrap_or_default();
        let (l, r) = (b.header.difficulty_bits, b.header.rarity_bits);
        let (nonce, d) = Sim::search("spec-vectors/nonce", &th, |seed, d| {
            seed[0] >= BLOCK_MIN_BYTE && ticket_wins_block(&ticket(d, &th), l, r)
        });
        b.header.nonce = nonce;
        b.header.trace_digest = d;
    }

    /// Decodes and validates the candidate as the node would, and records the verdict (committing a valid block).
    fn record(&mut self, c: &Candidate) {
        self.trainer.clear();
        let verdict = match borsh::from_slice::<Block>(&c.raw) {
            Err(_) => Err(BlockError::Encoding),
            Ok(block) => self
                .view(|v| transition::validate_block(&self.store, v, &block, c.clock, &StandIn, &self.trainer))
                .map(|executed| (block, executed)),
        };
        let raw = hex::encode(&c.raw);
        let step = match verdict {
            Ok((block, executed)) => {
                let root = executed.state_root;
                self.store.commit(executed.changes).unwrap_or_else(|_| unreachable!());
                self.hashes.push(block.header.hash().unwrap_or_default());
                self.headers.push(block.header.clone());
                *self.stats.entry("valid".into()).or_default() += 1;
                json!({"label": c.label, "block": raw, "node_clock": c.clock, "ok": true, "state_root": hex::encode(root), "train": self.trainer.take()})
            }
            Err(e) => {
                let code = block_code(&e);
                *self.stats.entry(code.clone()).or_default() += 1;
                json!({"label": c.label, "block": raw, "node_clock": c.clock, "ok": false, "error": code})
            }
        };
        self.steps.push(step);
    }

    fn candidate(block: &Block, label: &'static str) -> Candidate {
        Candidate { raw: encode(block).unwrap_or_default(), label, clock: block.header.timestamp + 5 }
    }

    /// A body whose paid shares are broken in one way (every way is one rule of `check_shares`); the header is updated to
    /// match unless `stale_root`, and re-sealed so the node reaches the share checks.
    #[allow(clippy::too_many_lines, reason = "one match arm per share defect, kept side by side")]
    fn broken_shares(&mut self, good: &Block, stale_root: bool) -> (Block, &'static str) {
        let round = good.header.template();
        let mut bad = good.clone();
        let n = self.rng.random_range(2..5usize);
        let mut list = self.shares_of(&round, n);
        let label = match self.rng.random_range(0..15u32) {
            0 => {
                list[0].template.height += 1;
                "share_height"
            }
            1 => {
                list[0].template.prev_hash[0] ^= 1;
                "share_parent"
            }
            2 => {
                list[0].template.table_version += 1;
                "share_table_version"
            }
            3 => {
                list[0].template.difficulty_bits += 1;
                "share_difficulty"
            }
            4 => {
                list[0].template.rarity_bits += 4_096;
                "share_rarity"
            }
            5 => {
                list[0].template.flags = 1;
                "share_flags"
            }
            6 => {
                list[0].template.chain_id = 2;
                "share_chain"
            }
            7 => {
                list[0].ticket[31] ^= 1;
                "share_ticket"
            }
            8 => {
                list[0].trace_digest[0] ^= 1;
                "share_digest"
            }
            9 => {
                list[0].nonce[0] ^= 1;
                "share_nonce"
            }
            10 => {
                let first = list[0].clone();
                list.insert(0, first);
                "share_duplicate"
            }
            11 => {
                list.reverse();
                if list.len() < 2 {
                    list.push(list[0].clone());
                }
                "share_unsorted"
            }
            12 => {
                // The attempt reaches the hash target but its score is below the share threshold.
                let miner = list[0].template.miner;
                let template = Template { miner, state_root: self.rng.random(), ..round.clone() };
                let th = template.hash().unwrap_or_default();
                let (l, b) = (template.difficulty_bits, template.rarity_bits);
                let (nonce, d) = Sim::search("spec-vectors/low-share", &th, |seed, d| {
                    seed[0] < SHARE_MIN_BYTE && ticket_wins_share(&ticket(d, &th), l, b)
                });
                list = vec![ShareLeaf { template, nonce, trace_digest: d, ticket: ticket(&d, &th) }];
                "share_low_score"
            }
            13 => {
                list = self.shares_of(&round, MAX_PAID_SHARES + 1);
                // `shares_of` caps at the limit: a list over the cap is built by hand from two rounds of leaves.
                let extra = self.shares_of(&round, 3);
                list.extend(extra);
                list.sort_by_key(ShareLeaf::sort_key);
                list.dedup();
                "share_over_cap"
            }
            _ => {
                list[0].template.version += 1;
                "share_version"
            }
        };
        bad.body.share_payouts = list;
        if !stale_root {
            bad.header.share_root = share_root(&bad.body.share_payouts).unwrap_or_default();
            Sim::reseal(&mut bad);
        }
        (bad, label)
    }

    #[allow(clippy::too_many_lines, reason = "one match arm per invalid-block mutation, kept side by side")]
    fn step(&mut self) {
        let txs = self.transactions();
        let mut dt =
            if self.rng.random_bool(0.2) { self.rng.random_range(1..60u64) } else { self.rng.random_range(60..400u64) };
        // Under the stall relief, one block in five is late: from just inside the grace to 50 minutes past it (ADR 0151, 0165).
        if self.stall_relief_from != u64::MAX && self.rng.random_bool(0.2) {
            dt = self.rng.random_range(590..3_000u64);
        }
        let mut req = TemplateRequest {
            miner: self.users[self.rng.random_range(0..self.users.len())].address(),
            timestamp: self.tip().timestamp + dt,
            candidates: txs,
            share_payouts: Vec::new(),
        };
        // The round of the block (table and difficulty) is known once it is assembled; its shares are then added.
        let Ok(open) = self.view(|v| transition::assemble(&self.store, v, &req, &StandIn, &self.trainer)) else {
            return;
        };
        let payouts = self.honest_shares(&open.template);
        req.share_payouts.clone_from(&payouts);
        let Ok(assembled) = self.view(|v| transition::assemble(&self.store, v, &req, &StandIn, &self.trainer)) else {
            return;
        };
        let good = Sim::seal(&assembled, payouts.clone(), false);

        if self.rng.random_bool(0.3) {
            let mut bad = good.clone();
            let tip = self.tip().clone();
            let mut raw: Option<Vec<u8>> = None;
            let mut clock: Option<u64> = None;
            let label: &'static str = match self.rng.random_range(0..27u32) {
                0 => {
                    bad.header.table_id = if bad.header.table_id == 1001 { 1002 } else { 1001 };
                    "table_id"
                }
                1 => {
                    bad.header.difficulty_bits += 1;
                    "difficulty"
                }
                2 => {
                    bad.header.rarity_bits += 4_096;
                    "rarity"
                }
                3 => {
                    bad.header.flags = 2;
                    "flags"
                }
                4 => {
                    bad.header.timestamp = tip.timestamp;
                    "timestamp"
                }
                5 => {
                    bad.header.state_root = [0xAB; 32];
                    Sim::reseal(&mut bad);
                    "state_root"
                }
                6 => {
                    bad.body.transactions.pop();
                    "tx_root"
                }
                7 => {
                    let f = &self.keys.faucet;
                    bad.body.transactions.push(build(
                        f.address(),
                        9_999,
                        TxKind::Transfer { to: f.address(), amount: 1, memo: vec![] },
                        &[(0, f)],
                    ));
                    bad.header.tx_root = tx_root(&bad.body.transactions).unwrap_or_default();
                    Sim::reseal(&mut bad);
                    "bad_nonce"
                }
                8 => {
                    // The nonce no longer replays to the trace digest in the header.
                    bad.header.nonce[0] ^= 1;
                    "wrong_nonce"
                }
                9 => {
                    bad = Sim::seal(&assembled, payouts.clone(), true);
                    "losing_ticket"
                }
                10 => {
                    // A lying digest: it meets the hash target, but the replay of the nonce gives another one.
                    let th = bad.header.template().hash().unwrap_or_default();
                    let (l, r) = (bad.header.difficulty_bits, bad.header.rarity_bits);
                    let (_, d) = Sim::search("spec-vectors/lie", &th, |_, d| ticket_wins_block(&ticket(d, &th), l, r));
                    bad.header.trace_digest = d;
                    "lying_digest"
                }
                11 => {
                    bad.header.chain_id = 2;
                    "chain_id"
                }
                12 => {
                    bad.header.height += 1;
                    "height"
                }
                13 => {
                    let f = &self.keys.faucet;
                    let mut t = build(
                        f.address(),
                        self.account(&f.address()).nonce,
                        TxKind::Transfer { to: f.address(), amount: 1, memo: vec![] },
                        &[(0, f)],
                    );
                    if let AuthSig::Ed25519(s) = &mut t.signatures[0].signature {
                        s[5] ^= 1;
                    }
                    bad.body.transactions.insert(0, t);
                    bad.header.tx_root = tx_root(&bad.body.transactions).unwrap_or_default();
                    Sim::reseal(&mut bad);
                    "bad_signature"
                }
                14 => {
                    // The liveness fallback of the committee design is gone: its flag is refused.
                    bad.header.flags = 1;
                    bad.header.timestamp = tip.timestamp + 1_800;
                    "fallback_flag"
                }
                15 => {
                    // The digest is the replay's and the ticket wins, but the score is below the block threshold.
                    let th = bad.header.template().hash().unwrap_or_default();
                    let (l, r) = (bad.header.difficulty_bits, bad.header.rarity_bits);
                    let (nonce, d) = Sim::search("spec-vectors/low-score", &th, |seed, d| {
                        seed[0] < BLOCK_MIN_BYTE && ticket_wins_block(&ticket(d, &th), l, r)
                    });
                    bad.header.nonce = nonce;
                    bad.header.trace_digest = d;
                    "low_score"
                }
                16 | 17 => {
                    let (b, l) = self.broken_shares(&good, false);
                    bad = b;
                    l
                }
                18 => {
                    // The root of the header does not match the body (a stale root).
                    bad = self.broken_shares(&good, true).0;
                    "share_root"
                }
                19 => {
                    bad.header.version = swanomaly_primitives::params::PROTOCOL_VERSION - 1;
                    "version"
                }
                20 => {
                    let mut bytes = encode(&bad).unwrap_or_default();
                    bytes.pop();
                    raw = Some(bytes);
                    "truncated"
                }
                21 => {
                    let mut bytes = encode(&bad).unwrap_or_default();
                    bytes.push(0);
                    raw = Some(bytes);
                    "trailing_byte"
                }
                22 => {
                    // A node whose clock is more than 300 s behind the block's timestamp (ADR 0151).
                    clock = Some(bad.header.timestamp.saturating_sub(301));
                    "future_block"
                }
                23 => {
                    // Valid but different paid shares: the state root no longer matches.
                    let round = good.header.template();
                    let n = self.rng.random_range(1..4usize);
                    bad.body.share_payouts = self.shares_of(&round, n);
                    bad.header.share_root = share_root(&bad.body.share_payouts).unwrap_or_default();
                    Sim::reseal(&mut bad);
                    "other_shares"
                }
                24 => {
                    bad.header.prev_hash[0] ^= 1;
                    "prev_hash"
                }
                25 => {
                    bad.body.transactions.push(bad.body.transactions.first().cloned().unwrap_or_else(|| {
                        let f = &self.keys.faucet;
                        build(f.address(), 0, TxKind::Transfer { to: f.address(), amount: 1, memo: vec![] }, &[(0, f)])
                    }));
                    bad.header.tx_root = tx_root(&bad.body.transactions).unwrap_or_default();
                    Sim::reseal(&mut bad);
                    "replayed_tx"
                }
                _ => {
                    bad.header.rarity_bits -= 4_096;
                    "rarity_low"
                }
            };
            let mut c = Sim::candidate(&bad, label);
            if let Some(r) = raw {
                c.raw = r;
            }
            if let Some(k) = clock {
                c.clock = k;
            }
            self.record(&c);
        }
        self.record(&Sim::candidate(&good, "valid"));
    }
}

/// SPA-10 (id 8010) at base weight 0, with a small network on a bound dataset hash (ADR 0172).
fn add_training_only(
    config: &mut swanomaly_state::genesis::GenesisConfig,
    models: &mut Vec<swanomaly_state::genesis::ModelGenesis>,
) -> anyhow::Result<()> {
    let mut e = config.tables.first().cloned().ok_or_else(|| anyhow::anyhow!("no table"))?;
    e.table_id = 8_010;
    e.code = *b"SPA-10";
    e.family = *b"SPA";
    e.sigil = 10;
    e.base_weight = 0;
    e.work_offset = 0;
    config.tables.push(e);
    config.tables.sort_by_key(|t| t.table_id);
    models.push(swanomaly_state::genesis::ModelGenesis {
        table_id: 8_010,
        task_version: 2,
        dim: 3,
        hidden: 2,
        params: swanomaly_primitives::state::ModelParams {
            k: 8,
            h: 8,
            lr_q16: 32_768,
            clip: 262_144,
            baseline_q16: 30_000,
        },
        weights: (0..swanomaly_state::genesis::model_weights(3, 2))
            .map(|j| i32::try_from(j * 977).unwrap_or(0) - 3_000)
            .collect(),
        data_hash: Some([0x43; 32]),
    });
    models.sort_by_key(|m| m.table_id);
    Ok(())
}

#[allow(clippy::too_many_lines, reason = "one optional argument after the other")]
fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).map_or(Ok(1), |s| s.parse())?;
    let blocks: usize = args.get(2).map_or(Ok(60), |s| s.parse())?;
    let out = args.get(3).cloned().unwrap_or_else(|| format!("spec-vectors-{seed}.json"));

    let keys = DevnetKeys::derive()?;
    let mut config = keys.genesis_config()?;
    // Models on every other table of the registry (the stand-in trainer does not care which), training from block 5: the corpus then
    // holds blocks before the start, blocks on a table with a model and blocks on a table without one.
    let models = config
        .tables
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 2 == 0)
        .map(|(i, t)| {
            // Layouts and parameters vary from model to model: several weight lengths, K and H (zero H included).
            let hidden = [0u16, 2, 0, 5][i / 2 % 4];
            let (k, h) = [(32, 8), (8, 0), (1, 3)][i / 2 % 3];
            let count = swanomaly_state::genesis::model_weights(3, hidden);
            swanomaly_state::genesis::ModelGenesis {
                table_id: t.table_id,
                task_version: 1,
                dim: 3,
                hidden,
                params: swanomaly_primitives::state::ModelParams {
                    k,
                    h,
                    lr_q16: 32_768,
                    clip: 262_144,
                    baseline_q16: 6_554,
                },
                weights: (0..count).map(|j| i32::try_from(j * 977 + i).unwrap_or(0) - 3_000).collect(),
                data_hash: None,
            }
        })
        .collect();
    let mut models: Vec<swanomaly_state::genesis::ModelGenesis> = models;
    // The first model is on the real-data task with a dataset hash bound by the genesis (ADR 0149 part C): the corpus then covers the
    // dataset record of the state and the hash the transition hands to the trainer. The stand-in trainer does not read the file.
    if let Some(first) = models.first_mut() {
        first.task_version = 2;
        first.data_hash = Some([0x42; 32]);
    }
    // An eighth argument `training-only` registers SPA-10 at base weight 0 with a model of its own (ADR 0172): every block of the corpus then
    // trains it as well as the drawn table's model.
    if args.get(7).is_some_and(|s| s == "training-only") {
        add_training_only(&mut config, &mut models)?;
    }
    config.training = swanomaly_state::genesis::TrainingGenesis { start_height: 5, models };
    // A seventh argument `mainnet-rules` runs the corpus under the mainnet's rules: stall relief from height 1 with a scale of 4 and the half-life of
    // 1,200 s (ADR 0151, 0153, 0165), with late blocks in the run.
    let mainnet_rules = args.get(6).is_some_and(|s| s == "mainnet-rules");
    if mainnet_rules {
        // Start well above the floor, so that the relief of a late block can show (the floor is 12 bits and the relief only lowers).
        config.initial_difficulty_bits = 18 * 65_536;
    }
    // A sixth argument `payout` gives the genesis a founder payout address (ADR 0164): the corpus then covers the credits that go to it.
    if args.get(5).is_some_and(|s| s == "payout") {
        config.founder_payout = Some(KeyPair::from_secret(&[0x77; 32]).address());
    }
    // A seventh argument `council` keeps three tables of the registry, so that the Council's deprecations reach the last one (ADR 0174).
    let council = args
        .get(6)
        .is_some_and(|s| s == "council")
        .then(|| [config.tables[0].table_id, config.tables[1].table_id, config.tables[2].table_id]);
    if let Some(kept) = council {
        config.tables.retain(|t| kept.contains(&t.table_id));
        config.training.models.retain(|m| kept.contains(&m.table_id));
    }
    let g = genesis::build(&config)?;
    let users: Vec<KeyPair> = (0..5u8).map(|i| KeyPair::from_secret(&[0x60 + i; 32])).collect();
    let mut sim = Sim {
        store: g.store,
        headers: vec![g.block.header.clone()],
        hashes: vec![g.hash],
        genesis_hash: g.hash,
        rng: StdRng::seed_from_u64(seed),
        users,
        multisig: None,
        hybrid_stage: 0,
        steps: Vec::new(),
        stats: BTreeMap::new(),
        keys,
        trainer: Recording::default(),
        founder_release_from: args.get(4).map_or(Ok(u64::MAX), |s| s.parse())?,
        stall_relief_from: if mainnet_rules { 1 } else { u64::MAX },
        stall_relief_scale: if mainnet_rules { 4 } else { 1 },
        asert_half_life: if mainnet_rules { 1_200 } else { swanomaly_primitives::params::ASERT_HALF_LIFE },
        council,
    };
    while sim.headers.len() <= blocks {
        sim.step();
    }
    let doc = json!({
        "seed": seed,
        "chain_id": CHAIN,
        "network": Network::Devnet.hrp(),
        "genesis": serde_json::to_value(GenesisFile::from_config(&config))?,
        "genesis_hash": hex::encode(g.hash),
        "replay": {"engine": "stand-in", "block_min_byte": BLOCK_MIN_BYTE, "share_min_byte": SHARE_MIN_BYTE},
        "trainer": {"engine": "stand-in"},
        "founder_release_from": sim.founder_release_from,
        "stall_relief_from": sim.stall_relief_from,
        "stall_relief_scale": sim.stall_relief_scale,
        "asert_half_life": sim.asert_half_life,
        "steps": sim.steps,
    });
    std::fs::write(&out, serde_json::to_string(&doc)?)?;
    let drawable = Overlay::new(&sim.store).draw_candidates()?.len();
    println!(
        "{out}: {} steps, verdicts {:?}, {drawable} drawable tables at the end",
        doc["steps"].as_array().map_or(0, Vec::len),
        sim.stats
    );
    Ok(())
}
