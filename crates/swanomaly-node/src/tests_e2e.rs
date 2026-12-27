//! Pre-testnet end-to-end gaps (ADR 0139, 0142): chain reorganisations and fast sync across a training-window closure, and the
//! difficulty above its floor.
//!
//! These tests run on the node's own `Chain` with the unit-test engines (`TestReplay` for the attempts, the hashing stand-in for the
//! training step, so that no simulator runs): what they exercise is the consensus state machine (held-out windows, model records,
//! the state root, undo data, snapshots, ASERT), not the simulators. The real simulators and the real trainer are covered by the
//! devnet scripts (`tools/train-window-devnet.sh`, `tools/e2e-heavy-devnet.sh`, `tools/e2e-soak-devnet.sh`).
//!
//! Each test prints its figures (`cargo test -p swanomaly-node --release e2e_ -- --nocapture`).
#![cfg(feature = "devnet")]
// Test-only style lints: these end-to-end scenarios are long and linear by design, print figures (float casts) and use short names.
#![allow(
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::items_after_statements,
    clippy::type_complexity,
    clippy::redundant_closure_for_method_calls
)]

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde_json::json;

use swanomaly_consensus::difficulty::work;
use swanomaly_consensus::lottery::ticket;
use swanomaly_consensus::rules::minimum_fee;
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_primitives::address::protocol_accounts::TABLE_COUNCIL;
use swanomaly_primitives::block::Block;
use swanomaly_primitives::hash::encode;
use swanomaly_primitives::params::{CYGNETS_PER_SWNM, REGISTRY_ACTIVATION_DELAY};
use swanomaly_primitives::state::DifficultyAnchor;
use swanomaly_primitives::transaction::{KeySignature, RegistryAction, SignedTransaction, Transaction, TxKind};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::{Backend, dispatch};
use swanomaly_state::Overlay;
use swanomaly_state::genesis::{self, Genesis};
use swanomaly_state::train::{HeldoutSums, ModelTrainer, TrainError, TrainRequest, Trained};
use swanomaly_state::transition::TemplateRequest;

use crate::chain::{Accepted, Chain, ChainError};
use crate::db::ChainDb;
use crate::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};
use crate::service::{Node, Shared};
use crate::snapshot::Snapshot;

/// A node clock far enough ahead of every test timestamp.
const CLOCK: u64 = DEVNET_GENESIS_TIME + 100_000_000;
/// The block whose acceptance closes the first held-out window with scored runs (window 1 = blocks 720..=1439).
const CLOSE: u64 = 1439;

/// The whole 228-row catalogue active (the draw spreads over the registry).
fn devnet() -> (DevnetKeys, Genesis) {
    let keys = DevnetKeys::derive().unwrap();
    let g = genesis::build(&keys.genesis_config().unwrap()).unwrap();
    (keys, g)
}

/// The genesis a running devnet starts from: the 12 launch tables, 8 of them with a model, so two blocks in three train a model.
fn devnet_launch() -> (DevnetKeys, Genesis) {
    let keys = DevnetKeys::derive().unwrap();
    let g = genesis::build(&keys.launch_genesis_config().unwrap()).unwrap();
    (keys, g)
}

/// Opens the chain of a node directory the way `Node::open` does (`<dir>/chain`).
fn open_at(dir: &Path, g: Option<&Genesis>) -> Chain {
    Chain::open(ChainDb::open(&dir.join("chain")).unwrap(), g).unwrap()
}

fn ts(height: u64, skew: u64) -> u64 {
    DEVNET_GENESIS_TIME + 120 * height + skew
}

fn miner(keys: &DevnetKeys, n: usize) -> Address {
    Address::from_ed25519_public_key(&keys.founders[n % 3].public_key())
}

/// Mines a block on the tip of `chain` at `timestamp` (not submitted).
fn mine_at(chain: &Chain, keys: &DevnetKeys, payout: Address, timestamp: u64) -> Block {
    let req = TemplateRequest { miner: payout, timestamp, candidates: vec![], share_payouts: vec![] };
    let assembled = chain.template(&req).unwrap();
    keys.mine(&assembled, vec![], chain.replay().as_ref()).unwrap()
}

/// Mines a block on the tip of `chain` and connects it there.
fn extend(chain: &mut Chain, keys: &DevnetKeys, payout: Address, timestamp: u64) -> Block {
    let block = mine_at(chain, keys, payout, timestamp);
    let height = block.header.height;
    assert!(matches!(chain.submit(block.clone(), CLOCK).unwrap(), Accepted::Extended { height: h, .. } if h == height));
    block
}

/// The model and held-out record of every model table, as text (they are part of the state root; this names what differs).
fn training_state(chain: &Chain) -> Vec<(u32, String)> {
    let overlay = Overlay::new(chain.store());
    overlay
        .model_tables()
        .unwrap()
        .into_iter()
        .map(|id| (id, format!("{:?} | {:?}", overlay.model(id).unwrap(), overlay.heldout(id).unwrap())))
        .collect()
}

/// Two chains are the same: tip, state root (store and header) and every model and window record.
fn assert_same(label: &str, x: &Chain, y: &Chain) {
    assert_eq!(x.height(), y.height(), "{label}: height");
    assert_eq!(x.tip_hash(), y.tip_hash(), "{label}: tip hash");
    assert_eq!(x.store().root(), y.store().root(), "{label}: state root");
    assert_eq!(x.tip().state_root, y.tip().state_root, "{label}: header state root");
    assert_eq!(x.store().root(), x.tip().state_root, "{label}: the state is the header's");
    assert_eq!(training_state(x), training_state(y), "{label}: models and windows");
}

/// A trainer that hands the weights back and scores nothing: a block built with it skips the training step.
struct Silent;

impl ModelTrainer for Silent {
    fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        Ok(Trained { weights: r.weights.to_vec(), heldout: HeldoutSums::default() })
    }
}

/// How many of the model tables have a frozen window, and which windows are open.
fn frozen_windows(chain: &Chain) -> (usize, BTreeSet<u64>, BTreeSet<u64>) {
    let overlay = Overlay::new(chain.store());
    let (mut frozen, mut open, mut frozen_ids) = (0, BTreeSet::new(), BTreeSet::new());
    for id in overlay.model_tables().unwrap() {
        if let Some(h) = overlay.heldout(id).unwrap() {
            open.insert(h.window);
            if let Some(f) = h.frozen {
                frozen += 1;
                frozen_ids.insert(f.window);
            }
        }
    }
    (frozen, open, frozen_ids)
}

fn deliver(chain: &mut Chain, blocks: &[Block]) -> Vec<Result<Accepted, ChainError>> {
    blocks.iter().map(|b| chain.submit(b.clone(), CLOCK)).collect()
}

fn reorganised(outcomes: &[Result<Accepted, ChainError>]) -> Vec<(u64, usize, Vec<u64>)> {
    outcomes
        .iter()
        .filter_map(|o| match o {
            Ok(Accepted::Reorganised { height, disconnected, .. }) => {
                Some((*height, disconnected.len(), disconnected.iter().map(|b| b.header.height).collect()))
            }
            _ => None,
        })
        .collect()
}

/// (A) A chain reorganisation that crosses the closure of a training window: the models, the open and frozen windows and the state
/// root roll back and replay to the same state on every node, whether the old branch, the new branch or both contain the closing
/// block; a reorganisation of about 445 blocks does the same; a branch that fails after its closing block leaves the node exactly where it was.
#[test]
fn e2e_reorganisations_across_the_training_window_closure() {
    let t0 = Instant::now();
    let (keys, g) = devnet_launch();
    let (da, db, dc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut a, mut b, mut c) =
        (open_at(da.path(), Some(&g)), open_at(db.path(), Some(&g)), open_at(dc.path(), Some(&g)));

    // Common prefix: blocks 1..=1435 on the three nodes.
    for i in 1..=1435u64 {
        let blk = mine_at(&a, &keys, keys.miner_address(), ts(i, 0));
        for chain in [&mut a, &mut b, &mut c] {
            assert!(matches!(chain.submit(blk.clone(), CLOCK).unwrap(), Accepted::Extended { .. }), "prefix {i}");
        }
    }
    let (frozen, open, frozen_windows_set) = frozen_windows(&a);
    assert_eq!(frozen, 0, "no window has closed with scored runs before block {CLOSE}");
    assert!(frozen_windows_set.is_empty());
    assert_eq!(open, BTreeSet::from([1]), "every model table is in window 1 at block 1435");
    assert_same("prefix a/b", &a, &b);
    assert_same("prefix a/c", &a, &c);
    eprintln!("A: prefix of 1,435 blocks on 3 nodes in {:.1} s", t0.elapsed().as_secs_f64());

    // ---- Round 1: three branches from block 1435 ------------------------------------------------------------------------------
    // X (founder 0, on the schedule): node a stops at 1438 (before the closure), node b goes on to 1441 (after it).
    for i in 1436..=1438u64 {
        let blk = extend(&mut a, &keys, miner(&keys, 0), ts(i, 0));
        assert!(matches!(b.submit(blk, CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    for i in 1439..=1441u64 {
        extend(&mut b, &keys, miner(&keys, 0), ts(i, 0));
    }
    // Y (founder 1, 7 s late): node c, longer and heavier than X, crosses the closure too.
    let mut y = Vec::new();
    let mut i = 1436u64;
    while c.height() < 1443 || c.tip_work() <= b.tip_work() || training_state(&c) == training_state(&b) {
        y.push(extend(&mut c, &keys, miner(&keys, 1), ts(i, 7)));
        i += 1;
        assert!(i < 1470, "Y never became heavier than X");
    }
    assert!(c.tip_work() > b.tip_work() && b.tip_work() > a.tip_work());
    let (fa, _, _) = frozen_windows(&a);
    let (fb, _, wb) = frozen_windows(&b);
    let (fc, oc, wc) = frozen_windows(&c);
    assert_eq!(
        (fa, wb.iter().copied().collect::<Vec<_>>(), wc.iter().copied().collect::<Vec<_>>()),
        (0, vec![1], vec![1])
    );
    assert!(fb > 0 && fc > 0 && oc == BTreeSet::from([2]), "window 1 is frozen on b and c, window 2 is open on c");
    assert_ne!(training_state(&b), training_state(&c), "the two closures froze different windows");
    assert_ne!(b.store().root(), c.store().root());
    let before_b = training_state(&b);

    let out_a = deliver(&mut a, &y);
    let out_b = deliver(&mut b, &y);
    let (ra, rb) = (reorganised(&out_a), reorganised(&out_b));
    eprintln!(
        "A round 1: node a (1438, closure not reached) reorganised {ra:?}; node b (1441, closure inside) reorganised {rb:?}"
    );
    assert_eq!(ra.len(), 1, "node a switches once");
    assert!(
        ra[0].0 >= CLOSE,
        "the new branch connects the closing block inside the reorganisation (a ended at {})",
        ra[0].0
    );
    assert_eq!(ra[0].1, 3, "a disconnects 1436..=1438");
    assert_eq!(rb.len(), 1, "node b switches once");
    assert_eq!(rb[0].1, 6, "b disconnects 1436..=1441");
    assert!(rb[0].2.contains(&CLOSE), "the disconnected branch of b contains the closing block 1439: {:?}", rb[0].2);
    assert!(out_a.iter().chain(out_b.iter()).all(Result::is_ok));
    assert_ne!(training_state(&b), before_b, "b's frozen window was rolled back and replaced");
    assert_same("round 1 a/c", &a, &c);
    assert_same("round 1 b/c", &b, &c);
    // The open window after the closure is empty at 1440 and filled afterwards: window 2 is open on the new tip.
    assert_eq!(frozen_windows(&a).1, BTreeSet::from([2]));
    // Durable: both nodes restart on the replayed state.
    drop(a);
    drop(b);
    let (mut a, mut b) = (open_at(da.path(), None), open_at(db.path(), None));
    assert_same("round 1 restart a/c", &a, &c);
    assert_same("round 1 restart b/c", &b, &c);
    for i in 1444..=1446u64 {
        let blk = extend(&mut c, &keys, miner(&keys, 2), ts(i, 3));
        assert!(matches!(a.submit(blk.clone(), CLOCK).unwrap(), Accepted::Extended { .. }));
        assert!(matches!(b.submit(blk, CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    assert_same("round 1 next blocks a/c", &a, &c);
    assert_same("round 1 next blocks b/c", &b, &c);
    eprintln!("A: round 1 done at height {} in {:.1} s", c.height(), t0.elapsed().as_secs_f64());

    // ---- Round 2: a deep reorganisation (fork at 1000, about 450 blocks on each side) ---------------------------------------
    let d_dir = tempfile::tempdir().unwrap();
    let mut d = open_at(d_dir.path(), Some(&g));
    for h in 1..=1000u64 {
        let blk = c.block(&c.hash_at(h).unwrap()).unwrap().unwrap();
        assert!(matches!(d.submit(blk, CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    let mut deep = Vec::new();
    let mut i = 1001u64;
    while d.tip_work() <= c.tip_work() + work(12 * 65_536) {
        deep.push(extend(&mut d, &keys, miner(&keys, 2), ts(i, 11)));
        i += 1;
        assert!(i < 1700, "branch D never became heavier");
    }
    let old_height = c.height();
    assert!(old_height - 1000 < 720 && d.height() - 1000 < 720, "both sides stay inside the 720-block guard");
    let before = c.store().root();
    for (label, chain) in [("a", &mut a), ("b", &mut b), ("c", &mut c)] {
        let t = Instant::now();
        let out = deliver(chain, &deep);
        let r = reorganised(&out);
        eprintln!(
            "A: round 2 node {label}: {} blocks delivered, reorganisation {:?} (depth {}), {:.2} s",
            deep.len(),
            r.iter().map(|(h, n, _)| (*h, *n)).collect::<Vec<_>>(),
            old_height - 1000,
            t.elapsed().as_secs_f64()
        );
        assert!(out.iter().all(Result::is_ok), "node {label}: {out:?}");
        assert_eq!(r.len(), 1, "node {label} switches once");
        assert!(r[0].1 > 440 && r[0].2.contains(&CLOSE), "node {label} disconnects the old closing block");
        assert!(r[0].0 > CLOSE, "the new branch carries its own closing block");
    }
    assert_ne!(before, d.store().root());
    assert_same("round 2 a/d", &a, &d);
    assert_same("round 2 b/d", &b, &d);
    assert_same("round 2 c/d", &c, &d);
    drop(c);
    let c = open_at(dc.path(), None);
    assert_same("round 2 restart c/d", &c, &d);
    eprintln!("A: round 2 done at height {} in {:.1} s", d.height(), t0.elapsed().as_secs_f64());

    // ---- Round 3: a branch that crosses the closure and then fails, behind the deep-reorganisation guard ------------------------
    // S forks at 1435 from the chain of d. Its blocks are honest until the first block drawn on a table with a model, past the
    // closing block, whose training step is skipped (a refused block). Node a (guard of 2 blocks) is told to take the branch: it
    // connects the honest blocks, the closing block among them, refuses the last and must restore the old chain bit for bit.
    let s_dir = tempfile::tempdir().unwrap();
    let mut s = open_at(s_dir.path(), Some(&g));
    for h in 1..=1435u64 {
        let blk = d.block(&d.hash_at(h).unwrap()).unwrap().unwrap();
        assert!(matches!(s.submit(blk, CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    let models: BTreeSet<u32> = Overlay::new(s.store()).model_tables().unwrap().into_iter().collect();
    let a_work = a.tip_work();
    let mut honest = Vec::new();
    let bad = loop {
        let h = s.height() + 1;
        let expected = s.expected_next().unwrap();
        let heavy_enough = s.tip_work().saturating_add(work(expected.difficulty_bits)) > a_work;
        if h > CLOSE && models.contains(&expected.table_id) && heavy_enough {
            let own = s.trainer();
            s.set_trainer(Arc::new(Silent));
            let blk = mine_at(&s, &keys, miner(&keys, 0), ts(h, 13));
            s.set_trainer(own);
            break blk;
        }
        honest.push(extend(&mut s, &keys, miner(&keys, 0), ts(h, 13)));
        assert!(h < 1800, "no model table was drawn");
    };
    let bad_hash = bad.header.hash().unwrap();
    eprintln!(
        "A: round 3: S = {} honest blocks (1436..={}) then a block at {} on table {} with a skipped step",
        honest.len(),
        s.height(),
        bad.header.height,
        bad.header.table_id
    );
    a.set_reorg_guard(2);
    let (tip, root, training) = (a.tip_hash(), a.store().root(), training_state(&a));
    for o in deliver(&mut a, &honest) {
        assert!(matches!(o, Ok(Accepted::SideChain { .. }) | Err(ChainError::DeepReorg { .. })), "{o:?}");
    }
    // With the scratch check of side blocks (an internal working paper) the block with the skipped step is refused before it
    // is stored: no pending reorganisation, nothing disconnected. The rest of the round covers what happens when that check skips a block (a
    // pruned node, a branch longer than its bound), so it goes on with the check switched off, as the round was written.
    // Which tables are drawn decides the length of S, and with one block more the honest part of S is already heavier than the tip of a: a then holds
    // a pending reorganisation to an honest block. Either way the refused block must leave it as it was.
    let pending = a.pending_reorg();
    let early = a.submit(bad.clone(), CLOCK);
    eprintln!("A: round 3: the scratch check refuses the block early with: {early:?}");
    assert!(matches!(early, Err(ChainError::Invalid(_))), "{early:?}");
    assert!(pending.is_none_or(|(tip, _)| honest.iter().any(|b| b.header.hash().unwrap() == tip)), "{pending:?}");
    assert!(a.header(&bad_hash).is_none());
    assert_eq!(a.pending_reorg(), pending, "the refused block records no pending reorganisation");
    assert_eq!((a.tip_hash(), a.store().root(), training_state(&a)), (tip, root, training.clone()));
    a.set_scratch_check(false);
    assert!(matches!(a.submit(bad.clone(), CLOCK), Err(ChainError::DeepReorg { .. })));
    assert_eq!(a.pending_reorg().map(|p| p.0), Some(bad_hash));
    let refused = a.confirm_reorg(&bad_hash, CLOCK).unwrap_err();
    eprintln!("A: round 3: the branch was refused with: {refused}");
    assert!(matches!(refused, ChainError::Invalid(_)), "{refused:?}");
    assert_eq!(
        (a.tip_hash(), a.store().root(), training_state(&a)),
        (tip, root, training),
        "the old chain is back, bit for bit"
    );
    assert_eq!(a.pending_reorg(), None);
    assert!(matches!(a.submit(bad, CLOCK), Err(ChainError::InvalidAncestor)), "the refused block stays refused");
    // The old chain keeps going, and a node that was never disturbed agrees.
    a.set_reorg_guard(720);
    let next_height = d.height() + 1;
    let next = extend(&mut d, &keys, miner(&keys, 1), ts(next_height, 0));
    assert!(matches!(a.submit(next, CLOCK).unwrap(), Accepted::Extended { .. }));
    assert_same("round 3 a/d", &a, &d);
    drop(a);
    assert_same("round 3 restart a/d", &open_at(da.path(), None), &d);
    eprintln!("A: whole test {:.1} s", t0.elapsed().as_secs_f64());
}

/// `get_model` of the given tables, through the RPC dispatcher of a node opened on `dir`.
fn rpc_models(dir: &Path, g: &Genesis, ids: &[u32]) -> Vec<serde_json::Value> {
    let shared = Shared::new(Node::open(dir, Some(g)).unwrap(), None);
    let backend: &dyn Backend = &shared;
    ids.iter().map(|id| dispatch(backend, "get_model", &json!({ "table_id": id }), false).unwrap()).collect()
}

/// (B) Fast sync across the closure of a training window, at the database level (the P2P transfer is `e2e_p2p_fast_sync_*`): a fresh
/// node installs the snapshot of block 1000, 1438, 1439 or 1440 with the headers up to it, opens on it, validates the blocks that
/// follow (the closing block of window 1 included, with its held-out seeds anchored on headers it has no body for) and ends with the
/// same state root, models and `get_model` as the node that never synced; a reorganisation of the closing block on the fast-synced
/// node works too.
#[test]
fn e2e_fast_sync_across_the_training_window_closure() {
    let t0 = Instant::now();
    let (keys, g) = devnet_launch();
    let model_ids: Vec<u32> =
        keys.launch_genesis_config().unwrap().training.models.iter().map(|m| m.table_id).collect();
    assert_eq!(model_ids.len(), 5);
    let da = tempfile::tempdir().unwrap();
    let mut a = open_at(da.path(), Some(&g));
    type Taken = (
        Snapshot,
        Vec<(swanomaly_primitives::hash::Hash, swanomaly_primitives::block::BlockHeader)>,
        Vec<(u32, String)>,
    );
    let mut taken: Vec<Taken> = Vec::new();
    for i in 1..=1445u64 {
        extend(&mut a, &keys, keys.miner_address(), ts(i, 0));
        if [1000, 1438, 1439, 1440].contains(&i) {
            let headers = (1..=i)
                .map(|h| {
                    let hash = a.hash_at(h).unwrap();
                    (hash, a.header(&hash).unwrap().clone())
                })
                .collect();
            taken.push((Snapshot::of(&a), headers, training_state(&a)));
        }
    }
    eprintln!("B: source chain of 1,445 blocks, 4 snapshots, in {:.1} s", t0.elapsed().as_secs_f64());
    drop(a);
    let a_models = rpc_models(da.path(), &g, &model_ids);
    assert_eq!(a_models.len(), 5);
    let mut a = open_at(da.path(), None);

    let mut synced_1438 = None;
    for (snap, headers, recorded) in taken {
        let height = snap.height;
        let dir = tempfile::tempdir().unwrap();
        drop(open_at(dir.path(), Some(&g)));
        // The file a peer serves, and its chunks, as fast sync downloads them.
        let path = snap.write(&dir.path().join("snapshots")).unwrap();
        let offer = crate::snapshot::offer(&path).unwrap();
        let mut bytes = Vec::new();
        for (index, expected) in offer.chunk_hashes.iter().enumerate() {
            let chunk = crate::snapshot::read_chunk(&path, u32::try_from(index).unwrap()).unwrap();
            assert_eq!(&crate::snapshot::chunk_hash(&chunk), expected, "chunk {index} of the snapshot at {height}");
            bytes.extend_from_slice(&chunk);
        }
        let snap_back = Snapshot::read(&path).unwrap();
        assert_eq!(snap_back, snap);
        assert_eq!(bytes.len() as u64, offer.size);
        ChainDb::open(&dir.path().join("chain"))
            .unwrap()
            .install_snapshot(&headers, &snap_back.entries.iter().cloned().collect())
            .unwrap();
        let mut f = open_at(dir.path(), Some(&g));
        assert_eq!(f.height(), height);
        assert_eq!(f.store().root(), f.tip().state_root, "the installed state is the checkpoint's");
        assert_eq!(training_state(&f), recorded, "models and windows at the checkpoint {height}");
        assert!(f.block(&f.hash_at(height).unwrap()).unwrap().is_none(), "no body at the checkpoint");
        let t = Instant::now();
        for h in height + 1..=1445 {
            let blk = a.block(&a.hash_at(h).unwrap()).unwrap().unwrap();
            assert!(
                matches!(f.submit(blk, CLOCK).unwrap(), Accepted::Extended { .. }),
                "block {h} after the snapshot at {height}"
            );
        }
        assert_same(&format!("fast sync at {height}"), &f, &a);
        eprintln!(
            "B: snapshot at {height}: {} entries, {} bytes in {} chunk(s); {} blocks replayed after it in {:.2} s; same root {} as the full node",
            snap.entries.len(),
            offer.size,
            offer.chunk_hashes.len(),
            1445 - height,
            t.elapsed().as_secs_f64(),
            hex::encode(&f.tip().state_root[..8])
        );
        drop(f);
        // Restart on its own database, then compare the RPC view with the full node's.
        let f = open_at(dir.path(), None);
        assert_same(&format!("fast sync at {height}, restarted"), &f, &a);
        drop(f);
        assert_eq!(rpc_models(dir.path(), &g, &model_ids), a_models, "get_model after a fast sync at {height}");
        if height == 1438 {
            synced_1438 = Some(dir);
        }
    }

    // A reorganisation on a fast-synced node: it fast-synced at 1438 and replayed 1439..=1445 (closing block 1439); a heavier branch
    // from block 1438 replaces them, and the new branch closes the window again.
    let dir = synced_1438.unwrap();
    let mut f = open_at(dir.path(), None);
    let zdir = tempfile::tempdir().unwrap();
    let mut z = open_at(zdir.path(), Some(&g));
    for h in 1..=1438u64 {
        let blk = a.block(&a.hash_at(h).unwrap()).unwrap().unwrap();
        z.submit(blk, CLOCK).unwrap();
    }
    let before_state = training_state(&a);
    let mut branch = Vec::new();
    let mut i = 1439u64;
    while z.height() < 1446 || z.tip_work() <= a.tip_work() || training_state(&z) == before_state {
        branch.push(extend(&mut z, &keys, miner(&keys, 1), ts(i, 5)));
        i += 1;
    }
    let before = training_state(&f);
    let out_f = deliver(&mut f, &branch);
    let out_a = deliver(&mut a, &branch);
    let (rf, ra) = (reorganised(&out_f), reorganised(&out_a));
    eprintln!("B: reorganisation of the closing block: fast-synced node {rf:?}, full node {ra:?}");
    assert_eq!((rf.len(), ra.len()), (1, 1));
    assert_eq!(rf[0].1, 7, "the fast-synced node disconnects 1439..=1445 (its own undo data)");
    assert!(rf[0].2.contains(&CLOSE));
    assert_ne!(training_state(&f), before);
    assert_same("reorganised fast-synced node vs the branch", &f, &z);
    assert_same("reorganised full node vs the branch", &a, &z);
    drop(f);
    assert_same("reorganised fast-synced node, restarted", &open_at(dir.path(), None), &z);
    eprintln!("B: whole test {:.1} s", t0.elapsed().as_secs_f64());
}

/// The difficulty rule written out independently of `swanomaly-consensus` (literal constants of the specification): the global ASERT
/// level, then the table's static offset and self-correcting term, then the split into rarity bits.
fn oracle_bits(chain: &Chain, table_id: u32) -> (i64, i64, i64) {
    let overlay = Overlay::new(chain.store());
    let table = overlay.table(table_id).unwrap().unwrap();
    let anchor: DifficultyAnchor = overlay.difficulty_anchor().unwrap();
    let h = i128::from(chain.height()) + 1;
    let dh = h - i128::from(anchor.height);
    let dt = i128::from(chain.tip().timestamp) - i128::from(anchor.parent_timestamp);
    let global = (i128::from(anchor.l) + ((120 * dh - dt) * 65_536).div_euclid(3_600)).clamp(786_432, 10_485_760);
    let l = (global + i128::from(table.entry.work_offset) + i128::from(table.u_t)).clamp(786_432, 10_485_760);
    let raw = ((i128::from(table.entry.alpha_q16) * l) >> 16) - i128::from(table.c_t);
    let low = i128::from(table.entry.cal_min);
    let clamped = raw.clamp(low, i128::from(table.entry.cal_max).max(low));
    let b = clamped - clamped.rem_euclid(4_096);
    (i64::try_from(global).unwrap(), i64::try_from(l).unwrap(), i64::try_from(b).unwrap())
}

/// The table the draw gives for the next block, written out independently of `swanomaly-consensus` (the specification of section 6.5): the
/// six ancestors newest first, padded with the genesis hash, the beacon stream, a uniform value by rejection sampling, a walk over the active
/// tables by table id. Only the XOF itself and the registry weights come from the shared code.
fn oracle_draw(chain: &Chain) -> u32 {
    let mut ancestors: Vec<[u8; 32]> =
        (0..6u64).filter_map(|i| chain.height().checked_sub(i).and_then(|h| chain.hash_at(h))).collect();
    while ancestors.len() < 6 {
        ancestors.push(chain.genesis_hash());
    }
    let parts: Vec<&[u8]> = ancestors.iter().map(<[u8; 32]>::as_slice).collect();
    let mut reader = swanomaly_primitives::hash::tagged_xof(swanomaly_primitives::tags::BEACON, &parts);
    let mut tables = Overlay::new(chain.store()).draw_candidates().unwrap();
    tables.retain(|c| c.weight > 0);
    tables.sort_by_key(|c| c.table_id);
    let total: u64 = tables.iter().map(|c| c.weight).sum();
    let limit = (1u128 << 64) / u128::from(total) * u128::from(total);
    let r = loop {
        let mut word = [0u8; 8];
        reader.fill(&mut word);
        let v = u64::from_le_bytes(word);
        if u128::from(v) < limit {
            break v % total;
        }
    };
    let mut cumulative = 0u64;
    for c in &tables {
        cumulative += c.weight;
        if cumulative > r {
            return c.table_id;
        }
    }
    unreachable!("the walk always ends")
}

/// (C) Difficulty above the floor, with no real mining: blocks arrive much faster, on, and much slower than the 120 s schedule
/// (and once after a stall of two days), and for every block the drawn table (rebuilt from the beacon of the six ancestors), the total difficulty, the rarity bits and the hash bits are the
/// ones the rule gives, computed here from the state before the block with the specification's constants; the ticket of the block
/// has the leading zeros its hash target needs; three nodes (one fed in order, one fed in reversed batches that go through the orphan
/// pool, one restarted at the end) agree on every header and on the final state.
#[test]
fn e2e_difficulty_above_the_floor_follows_the_asert_rule() {
    let t0 = Instant::now();
    let (keys, g) = devnet();
    let (da, db, dc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut a, mut b, mut c) =
        (open_at(da.path(), Some(&g)), open_at(db.path(), Some(&g)), open_at(dc.path(), Some(&g)));
    // This test is the oracle of the plain ASERT rule (parent timestamp); the stall relief of ADR 0151 has its own tests.
    for chain in [&mut a, &mut b, &mut c] {
        chain.set_stall_relief_from(u64::MAX);
    }
    let mut rng = StdRng::seed_from_u64(0xA5E27);
    let mut plan: Vec<(usize, u64)> = Vec::new();
    plan.extend((0..900).map(|_| (0, 1)));
    plan.extend((0..150).map(|_| (1, 600)));
    plan.extend((0..60).map(|_| (2, 120)));
    plan.extend((0..300).map(|_| (3, rng.random_range(1..=300u64))));
    plan.push((4, 30_000));
    plan.extend((0..120).map(|_| (5, 1)));
    plan.push((6, 200_000));
    plan.extend((0..30).map(|_| (7, 1)));
    let names = [
        "fast (1 s)",
        "slow (600 s)",
        "on schedule (120 s)",
        "random (1..=300 s)",
        "stall (30,000 s)",
        "fast again (1 s)",
        "stall (200,000 s)",
        "fast after it (1 s)",
    ];

    let mut blocks = Vec::new();
    let mut table_ids = BTreeSet::new();
    // Per fast block: (L, b) when the rarity cap of the drawn table is not below three quarters of L, so that b is free to follow L.
    let mut fast_free: Vec<Option<(i64, i64)>> = Vec::new();
    // Per phase: (first global L, last global L, min total L, max total L, mean rarity bits of the first/last 50 blocks).
    let mut series: Vec<Vec<(i64, i64, i64, i64)>> = vec![Vec::new(); names.len()];
    let mut time = DEVNET_GENESIS_TIME;
    for (n, (phase, dt)) in plan.iter().enumerate() {
        time += dt;
        let expected = a.expected_next().unwrap();
        assert_eq!(expected.table_id, oracle_draw(&a), "block {}: the drawn table against the rule", n + 1);
        let (global, l, b_bits) = oracle_bits(&a, expected.table_id);
        assert_eq!(
            (expected.difficulty_bits, expected.rarity_bits),
            (l, b_bits),
            "block {}: the node's fields against the rule",
            n + 1
        );
        let blk = mine_at(&a, &keys, keys.miner_address(), time);
        let hd = &blk.header;
        assert_eq!(
            (hd.table_id, hd.difficulty_bits, hd.rarity_bits),
            (expected.table_id, l, b_bits),
            "block {}",
            n + 1
        );
        // The hash bits are L - b (§6.8 step 2; L and b are the oracle's, checked above). With alpha 3/4 and the per-table
        // correction held at 0 (DRAFT-0175), b never passes three quarters of L, so at least a quarter of L is left to the hash.
        let hash_bits = l - b_bits;
        assert!(l >= 786_432 && b_bits >= 8 * 65_536 - 1, "block {}: L {l} b {b_bits}", n + 1);
        assert!(hash_bits >= l / 4 && hash_bits >= 3 * 65_536, "block {}: L {l} b {b_bits}", n + 1);
        // The ticket meets a target of at most 2^(256 - floor(hash bits) + 1).
        let tk = ticket(&hd.trace_digest, &hd.template().hash().unwrap());
        let value = ruint::aliases::U256::from_be_bytes(tk);
        let shift = usize::try_from((256 * 65_536 - hash_bits) >> 16).unwrap();
        assert!(
            value.leading_zeros() >= 255 - shift,
            "block {}: ticket has {} leading zeros for {} hash bits",
            n + 1,
            value.leading_zeros(),
            hash_bits as f64 / 65_536.0
        );
        assert!(matches!(a.submit(blk.clone(), CLOCK).unwrap(), Accepted::Extended { .. }));
        assert!(matches!(b.submit(blk.clone(), CLOCK).unwrap(), Accepted::Extended { .. }), "node b, block {}", n + 1);
        assert_eq!(b.expected_next().unwrap(), a.expected_next().unwrap(), "the next draw and difficulty agree");
        table_ids.insert(expected.table_id);
        series[*phase].push((global, l, b_bits, hash_bits));
        if *phase == 0 {
            let entry = Overlay::new(a.store()).table(expected.table_id).unwrap().unwrap().entry;
            let free = (i128::from(entry.alpha_q16) * i128::from(l)) >> 16 <= i128::from(entry.cal_max);
            fast_free.push(free.then_some((l, b_bits)));
        }
        blocks.push(blk);
    }
    // Node c gets the same blocks in reversed batches of 25: all but the lowest of a batch wait in the orphan pool.
    for batch in blocks.chunks(25) {
        let mut orphans = 0;
        for blk in batch.iter().rev() {
            if matches!(c.submit(blk.clone(), CLOCK).unwrap(), Accepted::Orphan { .. }) {
                orphans += 1;
            }
        }
        assert_eq!(orphans, batch.len() - 1);
    }
    assert_same("a/b", &a, &b);
    assert_same("a/c", &a, &c);
    for h in 1..=a.height() {
        let (ha, hb, hc) = (a.hash_at(h).unwrap(), b.hash_at(h).unwrap(), c.hash_at(h).unwrap());
        assert!(ha == hb && ha == hc, "height {h}");
    }
    drop(c);
    let mut restarted = open_at(dc.path(), None);
    restarted.set_stall_relief_from(u64::MAX);
    assert_same("a/c restarted", &a, &restarted);

    // What the phases did.
    let bits = |x: i64| x as f64 / 65_536.0;
    for (name, s) in names.iter().zip(&series) {
        let (first, last) = (s[0], s[s.len() - 1]);
        let max = s.iter().map(|x| x.1).max().unwrap();
        let min = s.iter().map(|x| x.1).min().unwrap();
        let mean = |f: &dyn Fn(&(i64, i64, i64, i64)) -> i64| {
            bits(s.iter().map(f).sum::<i64>() / i64::try_from(s.len()).unwrap())
        };
        eprintln!(
            "C: {name:<22} {:>4} blocks: global L {:.2} -> {:.2} bits; total L {:.2}..{:.2}; mean rarity b {:.2}, mean hash bits {:.2}",
            s.len(),
            bits(first.0),
            bits(last.0),
            bits(min),
            bits(max),
            mean(&|x| x.2),
            mean(&|x| x.3)
        );
    }
    let fast = &series[0];
    assert_eq!(fast[0].0, 786_432, "the first block is at the floor");
    assert!(fast.windows(2).all(|w| w[1].0 > w[0].0), "every fast block raises the global level");
    assert!(bits(fast[fast.len() - 1].0) > 41.0, "900 blocks 119 s early raise the level by about 29.7 bits");
    let mean_b = |s: &[(i64, i64, i64, i64)]| s.iter().map(|x| x.2).sum::<i64>() / i64::try_from(s.len()).unwrap();
    let mean_h = |s: &[(i64, i64, i64, i64)]| s.iter().map(|x| x.3).sum::<i64>() / i64::try_from(s.len()).unwrap();
    // Some tables are capped in rarity: a draw of them says nothing about whether b follows L, so both windows are taken over the other
    // blocks. There b is three quarters of L rounded down to 1/16 bit, so the two means rise together up to that rounding.
    let window = |w: &[Option<(i64, i64)>]| {
        let free: Vec<(i64, i64)> = w.iter().flatten().copied().collect();
        assert!(free.len() >= 40, "{} uncapped blocks of 50", free.len());
        let n = free.len() as f64;
        (free.iter().map(|x| x.0 as f64).sum::<f64>() / n, free.iter().map(|x| x.1 as f64).sum::<f64>() / n)
    };
    let ((l_first, b_first), (l_last, b_last)) = (window(&fast_free[..50]), window(&fast_free[850..900]));
    eprintln!(
        "RISE all_b {:.3} free_l {:.3} free_b {:.3}",
        (mean_b(&fast[850..]) - mean_b(&fast[..50])) as f64 / 65_536.0,
        (l_last - l_first) / 65_536.0,
        (b_last - b_first) / 65_536.0
    );
    assert!(l_last - l_first > 20.0 * 65_536.0, "the level itself rose");
    assert!(b_last - b_first > 0.75 * (l_last - l_first) - 4_096.0, "rarity bits follow the level up");
    assert!(mean_h(&fast[850..]) > mean_h(&fast[..50]) + 3 * 65_536, "hash bits follow the level up");
    let slow = &series[1];
    assert!(slow.windows(2).all(|w| w[1].0 < w[0].0), "every slow block lowers the global level");
    assert!(slow[slow.len() - 1].0 < fast[fast.len() - 1].0 - 15 * 65_536);
    let schedule = &series[2];
    assert!(schedule[1..].iter().all(|x| x.0 == schedule[1].0), "blocks exactly on the schedule keep the global level");
    // ASERT is anchored on the absolute schedule: a stall clamps the level at the floor and the schedule deficit it leaves must be made up
    // by fast blocks before the level rises again.
    let (stalled, again, after) = (&series[4], &series[5], &series[7]);
    assert!(stalled[0].0 > 786_432, "the stall block itself is still priced on the level before it");
    assert_eq!(again[0].0, 786_432, "the block after a 30,000 s stall is at the floor");
    assert!(again.windows(2).all(|w| w[1].0 >= w[0].0), "fast blocks never lower the level");
    assert!(again[again.len() - 1].0 > 786_432 + 65_536, "and once the deficit is made up they lift it again");
    assert!(
        after.iter().all(|x| x.0 == 786_432),
        "after a 200,000 s stall the level stays at the floor for the next 30 fast blocks"
    );
    assert!(
        table_ids.len() > 100,
        "the draw spreads over the registry: {} tables in {} blocks",
        table_ids.len(),
        blocks.len()
    );

    // The self-correcting terms stay inside their clamps and the active ones re-centre (ADR 0118).
    let overlay = Overlay::new(a.store());
    let tables = overlay.tables().unwrap();
    let active: Vec<_> = tables.iter().filter(|t| t.status == 1).collect();
    assert!(tables.iter().all(|t| t.u_t.abs() <= 4 * 65_536 && t.c_t == 0));
    let sum: i64 = active.iter().map(|t| t.u_t).sum();
    assert!(
        (0..i64::try_from(active.len()).unwrap()).contains(&sum),
        "sum of u_t {sum} over {} active tables",
        active.len()
    );
    eprintln!(
        "C: {} blocks, {} distinct tables drawn, 3 nodes agree, {:.1} s",
        blocks.len(),
        table_ids.len(),
        t0.elapsed().as_secs_f64()
    );
}

// ---- (B) over the network: real `service::run` nodes on loopback, each in its own runtime --------------------------------------------

/// One JSON-RPC call over a raw TCP connection (the node's server answers `Connection: close`).
async fn call(port: u16, method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    call_as(port, None, method, params).await
}

/// `call` with the bearer token of the admin methods.
async fn call_as(
    port: u16,
    token: Option<&str>,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let auth = token.map_or_else(String::new, |t| format!("Authorization: Bearer {t}\r\n"));
    for _ in 0..40 {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
        let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| e.to_string())?;
        let request = format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(request.as_bytes()).await.map_err(|e| e.to_string())?;
        let mut reply = Vec::new();
        socket.read_to_end(&mut reply).await.map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&reply).into_owned();
        let payload = text.split("\r\n\r\n").nth(1).ok_or("no body")?;
        let value: serde_json::Value = serde_json::from_str(payload).map_err(|e| format!("{e}: {payload}"))?;
        if let Some(error) = value.get("error") {
            if error.to_string().contains("rate") {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                continue;
            }
            return Err(error.to_string());
        }
        return Ok(value["result"].clone());
    }
    Err("rate limited".into())
}

// Every fixed port of these tests is below 32768: from there up the system gives ports to outgoing connections, and the tests open thousands.
struct Peer {
    rt: Option<tokio::runtime::Runtime>,
    rpc: u16,
}

impl Peer {
    fn stop(&mut self) {
        if let Some(rt) = self.rt.take() {
            rt.shutdown_timeout(std::time::Duration::from_secs(20));
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts `service::run` for a node in its own runtime. `boot` is a multiaddress with the peer id of the node to join.
#[allow(clippy::too_many_arguments)]
fn start_peer(
    dir: &Path,
    g: &Genesis,
    ports: (u16, u16),
    boot: Option<String>,
    producer: Option<Arc<DevnetKeys>>,
    fast_sync: Option<crate::fast_sync::Checkpoint>,
) -> Peer {
    start_peer_guarded(dir, g, ports, boot, producer, fast_sync, 720)
}

/// `start_peer` with the deep-reorganisation guard of the node set to `reorg_guard` blocks.
#[allow(clippy::too_many_arguments)]
fn start_peer_guarded(
    dir: &Path,
    g: &Genesis,
    ports: (u16, u16),
    boot: Option<String>,
    producer: Option<Arc<DevnetKeys>>,
    fast_sync: Option<crate::fast_sync::Checkpoint>,
    reorg_guard: u64,
) -> Peer {
    std::fs::create_dir_all(dir).unwrap();
    let identity = dir.join("p2p-identity");
    if !identity.exists() {
        std::fs::write(&identity, swanomaly_p2p::Keypair::generate_ed25519().to_protobuf_encoding().unwrap()).unwrap();
    }
    // A node whose RPC port is taken keeps running without RPC and only logs it, so the test would report a height that is never reached.
    for port in [ports.0, ports.1] {
        if let Err(error) = std::net::TcpListener::bind(("127.0.0.1", port)) {
            panic!("port {port} of a test node is not free: {error}");
        }
    }
    let config = crate::service::NodeConfig {
        data_dir: dir.to_path_buf(),
        genesis: Some(g.clone()),
        rpc: Some(format!("127.0.0.1:{}", ports.0).parse().unwrap()),
        grpc: None,
        trusted_proxies: swanomaly_rpc::TrustedProxies::none(),
        metrics: None,
        p2p_listen: vec![format!("/ip4/127.0.0.1/tcp/{}", ports.1).parse().unwrap()],
        max_inbound: None,
        single_link: false,
        mesh_publish: false,
        help: None,
        serve_limit_mb_per_hour: None,
        bootnodes: boot.into_iter().map(|b| b.parse().unwrap()).collect(),
        dns_seeds: Some(Vec::new()),
        asmap: None,
        fast_sync,
        snapshot_interval: 1,
        devnet: producer.clone(),
        produce_every: producer.map(|_| std::time::Duration::from_millis(5)),
        leave_to_miners: Vec::new(),
        schedule_time: true,
        real_data_dir: None,
        mine_while_behind: false,
        reorg_guard,
        prune: false,
    };
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    rt.spawn(async move {
        let _ = crate::service::run(config).await;
    });
    Peer { rt: Some(rt), rpc: ports.0 }
}

fn peer_multiaddr(dir: &Path, p2p_port: u16) -> String {
    let key =
        swanomaly_p2p::Keypair::from_protobuf_encoding(&std::fs::read(dir.join("p2p-identity")).unwrap()).unwrap();
    format!("/ip4/127.0.0.1/tcp/{p2p_port}/p2p/{}", key.public().to_peer_id())
}

fn wait_height(client: &tokio::runtime::Runtime, port: u16, target: u64, seconds: u64) -> u64 {
    let deadline = Instant::now() + std::time::Duration::from_secs(seconds);
    loop {
        if let Ok(info) = client.block_on(call(port, "get_network_info", json!({}))) {
            let h = info["height"].as_u64().unwrap();
            if h >= target {
                return h;
            }
        }
        assert!(Instant::now() < deadline, "node on port {port} did not reach height {target} in {seconds} s");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

fn header_at(client: &tokio::runtime::Runtime, port: u16, height: u64) -> serde_json::Value {
    client.block_on(call(port, "get_header", json!({ "height": height }))).unwrap()["header"].clone()
}

/// Same header at `height` (hash and state root) and same `get_model` of every table on two nodes that are both at `height`.
fn same_view(client: &tokio::runtime::Runtime, label: &str, a: u16, b: u16, height: u64, ids: &[u32]) {
    let (ha, hb) = (header_at(client, a, height), header_at(client, b, height));
    assert_eq!((&ha["hash"], &ha["state_root"]), (&hb["hash"], &hb["state_root"]), "{label}: header at {height}");
    for id in ids {
        let (ma, mb) = (
            client.block_on(call(a, "get_model", json!({ "table_id": id }))).unwrap(),
            client.block_on(call(b, "get_model", json!({ "table_id": id }))).unwrap(),
        );
        assert_eq!(ma, mb, "{label}: get_model of {id}");
    }
}

/// A first sync asks faster than one peer serves (a burst, then `PEER_REFILL` units a second) and is refused now and then. It must go on at the
/// rate the peer offers: 500 blocks from one peer are 25 units a second for 13 s after the burst. Waiting for the body timeout after a refusal,
/// the node stood still for 30 to 45 s each time and needed more than a minute.
#[test]
fn e2e_p2p_a_first_sync_from_one_peer_does_not_pause_when_refused() {
    let (keys, g) = devnet_launch();
    let keys = Arc::new(keys);
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let base: u16 = 19_460;

    let pdir = root.path().join("producer");
    let mut producer = start_peer(&pdir, &g, (base + 1, base), None, Some(Arc::clone(&keys)), None);
    wait_height(&client, base + 1, 500, 600);
    producer.stop();
    let _producer = start_peer(&pdir, &g, (base + 1, base), None, None, None);
    let top = wait_height(&client, base + 1, 500, 60);
    let boot = peer_multiaddr(&pdir, base);

    let t = Instant::now();
    let _fresh = start_peer(&root.path().join("fresh"), &g, (base + 11, base + 10), Some(boot), None, None);
    wait_height(&client, base + 11, top, 300);
    let took = t.elapsed().as_secs_f64();
    eprintln!("first sync of {top} blocks from one peer: {took:.1} s");
    assert!(took < 28.0, "the sync stood still after a refusal: {took:.1} s for {top} blocks");
}

/// (B, over the network) The real node loop on loopback: a producer reaches block 1450 (the first window closes at 1439), restarts as a plain
/// node, and serves a node that syncs from genesis and nodes that fast-sync from the snapshot of block 1420 (before the closure), 1438, 1439 (the
/// closing block) and 1440 (after it): every one of them ends on the same header, state root and `get_model` of every table as the producer.
#[test]
fn e2e_p2p_fast_sync_across_the_training_window_closure() {
    let t0 = Instant::now();
    let (keys, g) = devnet_launch();
    let ids: Vec<u32> = keys.launch_genesis_config().unwrap().training.models.iter().map(|m| m.table_id).collect();
    let keys = Arc::new(keys);
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let base: u16 = 18_700;

    let pdir = root.path().join("producer");
    let mut producer = start_peer(&pdir, &g, (base + 1, base), None, Some(Arc::clone(&keys)), None);
    wait_height(&client, base + 1, 1_450, 600);
    eprintln!("B/net: producer at 1,450 after {:.1} s", t0.elapsed().as_secs_f64());
    producer.stop();
    // The same node again, without the producer: it serves its chain and its snapshots.
    let producer = start_peer(&pdir, &g, (base + 1, base), None, None, None);
    let top = wait_height(&client, base + 1, 1_450, 60);
    let boot = peer_multiaddr(&pdir, base);
    let hash_at = |h: u64| -> [u8; 32] {
        hex::decode(header_at(&client, base + 1, h)["hash"].as_str().unwrap()).unwrap().try_into().unwrap()
    };
    for id in &ids {
        let m = client.block_on(call(base + 1, "get_model", json!({ "table_id": id }))).unwrap();
        assert_eq!(m["last_frozen_window"]["window"], 1, "table {id}: window 1 is frozen at the producer");
        assert!(m["last_frozen_window"]["n"].as_u64().unwrap() > 0);
    }

    // A node that syncs the whole chain.
    let mut full = start_peer(&root.path().join("full"), &g, (base + 11, base + 10), Some(boot.clone()), None, None);
    let t = Instant::now();
    wait_height(&client, base + 11, top, 300);
    same_view(&client, "full sync", base + 1, base + 11, top, &ids);
    eprintln!("B/net: node synced from genesis to {top} in {:.1} s", t.elapsed().as_secs_f64());
    full.stop();

    // Nodes that fast-sync.
    for (i, checkpoint) in [1_420u64, 1_438, 1_439, 1_440].into_iter().enumerate() {
        let i = u16::try_from(i).unwrap();
        let dir = root.path().join(format!("fast{checkpoint}"));
        let t = Instant::now();
        let mut fast = start_peer(
            &dir,
            &g,
            (base + 21 + 2 * i, base + 20 + 2 * i),
            Some(boot.clone()),
            None,
            Some(crate::fast_sync::Checkpoint { height: checkpoint, hash: hash_at(checkpoint) }),
        );
        wait_height(&client, fast.rpc, top, 300);
        same_view(&client, &format!("fast sync at {checkpoint}"), base + 1, fast.rpc, top, &ids);
        let below = client.block_on(call(fast.rpc, "get_block", json!({ "height": checkpoint - 5 })));
        assert!(below.is_err(), "no block body below the snapshot at {checkpoint}");
        let held = client.block_on(call(fast.rpc, "get_block", json!({ "height": checkpoint + 1 })));
        assert!(held.is_ok(), "the block after the snapshot at {checkpoint} was replayed and kept");
        eprintln!(
            "B/net: fast sync at {checkpoint}: {} blocks replayed after the snapshot, same header, state root and models as the producer at {top}, {:.1} s",
            top - checkpoint,
            t.elapsed().as_secs_f64()
        );
        fast.stop();
    }
    drop(producer);
    eprintln!("B/net: whole test {:.1} s", t0.elapsed().as_secs_f64());
}

/// Measurement, not a check (D): what one node pays to accept each block of a devnet run with the REAL simulators and the REAL trainer.
/// `tools/e2e-heavy-devnet.sh` exports the genesis and the raw blocks; this replays them on a fresh chain with `ReferenceReplay` and
/// `ReferenceTrainer` (what a node runs), timing, per block, the replay of the winning attempt alone and the whole acceptance (attempt, shares,
/// execution, training step, database write). Run with
/// `E2E_GENESIS=<genesis-for-replay.json> E2E_BLOCKS=<blocks.hex> cargo test --release -p swanomaly-node --lib e2e_measure -- --ignored --nocapture`.
#[test]
#[ignore = "measurement: needs E2E_GENESIS and E2E_BLOCKS"]
fn e2e_measure_the_replay_cost_of_real_blocks() {
    use swanomaly_consensus::lottery::attempt_seed;
    use swanomaly_state::replay::AttemptReplay;
    let (Ok(genesis_path), Ok(blocks_path)) = (std::env::var("E2E_GENESIS"), std::env::var("E2E_BLOCKS")) else {
        panic!("set E2E_GENESIS and E2E_BLOCKS")
    };
    let file: crate::genesis_file::GenesisFile =
        serde_json::from_str(&std::fs::read_to_string(genesis_path).unwrap()).unwrap();
    let g = genesis::build(&file.to_config().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut chain = open_at(dir.path(), Some(&g));
    chain.set_replay(Arc::new(crate::replay::ReferenceReplay));
    chain.set_trainer(Arc::new(crate::train::ReferenceTrainer));
    // (table, ms of the attempt replay, ms of the whole acceptance, shares in the body, trained)
    let mut rows: Vec<(u32, f64, f64, usize, bool)> = Vec::new();
    let models: BTreeSet<u32> = Overlay::new(chain.store()).model_tables().unwrap().into_iter().collect();
    for line in std::fs::read_to_string(blocks_path).unwrap().lines() {
        let block: Block = borsh::from_slice(&hex::decode(line.trim()).unwrap()).unwrap();
        let hd = block.header.clone();
        let seed = attempt_seed(&hd.template().hash().unwrap(), &hd.nonce);
        let t = Instant::now();
        let replayed =
            crate::replay::ReferenceReplay.replay(hd.table_id, hd.table_version, &seed, hd.rarity_bits).unwrap();
        let replay_ms = t.elapsed().as_secs_f64() * 1e3;
        assert!(replayed.wins_block, "the winning attempt of block {} replays as a win", hd.height);
        let shares = block.body.share_payouts.len();
        let t = Instant::now();
        let accepted = chain.submit(block, CLOCK).unwrap();
        let total_ms = t.elapsed().as_secs_f64() * 1e3;
        assert!(matches!(accepted, Accepted::Extended { .. }), "block {}: {accepted:?}", hd.height);
        rows.push((hd.table_id, replay_ms, total_ms, shares, models.contains(&hd.table_id)));
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    eprintln!("replayed {} real blocks; final root {}", rows.len(), hex::encode(chain.tip().state_root));
    eprintln!(
        "{:>6} {:>6} {:>8} {:>10} {:>10} {:>10} {:>10}",
        "table", "blocks", "shares", "replay ms", "accept ms", "max ms", "step ms*"
    );
    let tables: BTreeSet<u32> = rows.iter().map(|r| r.0).collect();
    for table in tables {
        let mine: Vec<_> = rows.iter().filter(|r| r.0 == table).collect();
        let mut replay: Vec<f64> = mine.iter().map(|r| r.1).collect();
        let mut total: Vec<f64> = mine.iter().map(|r| r.2).collect();
        let mut rest: Vec<f64> = mine.iter().map(|r| r.2 - r.1 * (1.0 + r.3 as f64)).collect();
        eprintln!(
            "{table:>6} {:>6} {:>8} {:>10.1} {:>10.1} {:>10.1} {:>10.1}",
            mine.len(),
            mine.iter().map(|r| r.3).sum::<usize>(),
            median(&mut replay),
            median(&mut total),
            total.iter().copied().fold(0.0, f64::max),
            median(&mut rest)
        );
    }
    let all: f64 = rows.iter().map(|r| r.2).sum();
    eprintln!(
        "(median figures per table; * = acceptance minus the replay of the attempt and of each paid share: execution, training step and database write)"
    );
    eprintln!(
        "total acceptance time {:.1} s for {} blocks = {:.0} ms per block on average",
        all / 1e3,
        rows.len(),
        all / rows.len() as f64
    );
}

/// KNOWN DEFECT (found by `tools/e2e-heavy-devnet.sh`, devnet producer only, not consensus): when the drawn table is one the producer leaves to real
/// miners (`--leave-to-miners`), `produce` still assembles the complete template, training step included, under the node lock at every tick, and only
/// then sees that the table is not its own. On a table whose step costs 0.5 to 1.4 s (OCE-01, ATM-03, SPA-02, ATM-04) a 200 ms tick keeps the lock
/// taken nearly all the time and starves the miner's `get_template`, `submit_share` and `submit_block` (an OCE-01 block took 4 min 15 s instead of
/// about 20 s). The table is known from `expected_next()` before any template is built; this test says the step must not run for a table that is left.
/// Run with `--ignored`; it fails today.
#[test]
#[ignore = "known defect: the devnet producer runs the training step of a table it leaves to miners"]
fn e2e_producer_does_not_run_the_training_step_of_a_table_left_to_miners() {
    use std::sync::atomic::{AtomicU64, Ordering};
    struct Counting(Arc<AtomicU64>);
    impl ModelTrainer for Counting {
        fn train(&self, r: &TrainRequest<'_>) -> Result<Trained, TrainError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            swanomaly_state::train::StandInTrainer.train(r)
        }
    }
    let (keys, g) = devnet_launch();
    let dir = tempfile::tempdir().unwrap();
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None);
    let backend: &dyn Backend = &shared;
    let calls = Arc::new(AtomicU64::new(0));
    shared.use_trainer(Arc::new(Counting(Arc::clone(&calls))));
    let mut rng = StdRng::seed_from_u64(3);
    // Advance until the next draw is a table that has a model.
    let table = loop {
        let table =
            u32::try_from(dispatch(backend, "get_draw", &json!({}), false).unwrap()["table_id"].as_u64().unwrap())
                .unwrap();
        if dispatch(backend, "get_model", &json!({ "table_id": table }), false).is_ok() {
            break table;
        }
        crate::service::produce_block(&shared, &keys, &mut rng).unwrap();
    };
    let before = calls.load(Ordering::SeqCst);
    let outcome = crate::service::produce_block_unless(&shared, &keys, &mut rng, &[table]).unwrap();
    assert!(outcome.is_none(), "the drawn table {table} is left to miners: nothing is produced");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        before,
        "the producer ran the training step of table {table}, which it then left to the miners (a step of 0.5 to 1.4 s on the heavy tables, under the node lock, at every tick)"
    );
}

// ---- (E) over the network: a node on a lighter branch adopts the heavier branch of a peer (runbook W3) --------------------------------
//
// The testnet stalled at height 1,051 on 2026-12-14. A replacement of the stuck block was mined elsewhere and the nodes did not follow it: it had
// to be submitted to every node by hand. These tests rebuild that situation with two real nodes (`service::run`, real gossip and request/response
// sync on loopback): the nodes share a chain of `FORK_PREFIX` blocks (far above the first 64 heights, as on the testnet), node B then sits on a
// lighter branch of `k` blocks and node A on a heavier one. B must end on A's branch with no block submitted to B. The devnet difficulty stays at
// its floor, so a branch weighs its number of blocks.

/// Blocks both nodes share before the fork.
const FORK_PREFIX: u64 = 120;

/// What a fork test needs: the shared blocks, the branch node B sits on, and the heavier branch (one block longer).
struct Branches {
    prefix: Vec<Block>,
    old: Vec<Block>,
    repair: Vec<Block>,
}

/// Mines `n` blocks on the tip of `chain` for miner `who` (the skew makes the blocks of two branches differ).
fn extend_branch(chain: &mut Chain, keys: &DevnetKeys, n: u64, who: usize, skew: u64) -> Vec<Block> {
    let from = chain.height();
    (1..=n).map(|i| extend(chain, keys, miner(keys, who), ts(from + i, skew))).collect()
}

/// A shared prefix, a branch of `k` blocks (the old tip of node B) and a branch of `k + 1` blocks (the repair), both from the prefix.
fn fork_branches(keys: &DevnetKeys, g: &Genesis, root: &Path, k: u64) -> Branches {
    std::fs::create_dir_all(root.join("builder-repair")).unwrap();
    std::fs::create_dir_all(root.join("builder-old")).unwrap();
    let mut repair_chain = open_at(&root.join("builder-repair"), Some(g));
    let prefix = extend_branch(&mut repair_chain, keys, FORK_PREFIX, 0, 0);
    let mut old_chain = open_at(&root.join("builder-old"), Some(g));
    for block in &prefix {
        assert!(matches!(old_chain.submit(block.clone(), CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    let old = extend_branch(&mut old_chain, keys, k, 1, 7);
    let repair = extend_branch(&mut repair_chain, keys, k + 1, 2, 11);
    assert!(old_chain.tip_work() < repair_chain.tip_work(), "the repair branch is the heavier one");
    assert_ne!(old[0].header.hash().unwrap(), repair[0].header.hash().unwrap(), "two different branches");
    Branches { prefix, old, repair }
}

/// Writes the chain `parts` (in order) into the data directory of a node that is not running.
fn seed_node(dir: &Path, g: &Genesis, parts: &[&[Block]]) {
    std::fs::create_dir_all(dir).unwrap();
    let mut chain = open_at(dir, Some(g));
    for block in parts.iter().copied().flatten() {
        assert!(matches!(chain.submit(block.clone(), CLOCK).unwrap(), Accepted::Extended { .. }));
    }
}

fn hash_hex(block: &Block) -> String {
    hex::encode(block.header.hash().unwrap())
}

/// `submit_block` on a node's JSON-RPC: what a miner or an operator does (the node gossips what it accepts). Returns the node's verdict.
fn rpc_submit(client: &tokio::runtime::Runtime, port: u16, block: &Block) -> String {
    let raw = hex::encode(swanomaly_primitives::hash::encode(block).unwrap());
    let reply = client.block_on(call(port, "submit_block", json!({ "raw": raw }))).unwrap();
    assert_eq!(reply["hash"], hash_hex(block));
    reply["status"].as_str().unwrap().to_string()
}

/// `get_network_info`, waiting for the RPC server of a node that has just started.
fn network_info(client: &tokio::runtime::Runtime, port: u16) -> serde_json::Value {
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match client.block_on(call(port, "get_network_info", json!({}))) {
            Ok(info) => return info,
            Err(e) => assert!(Instant::now() < deadline, "node on port {port} does not answer: {e}"),
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn wait_peers(client: &tokio::runtime::Runtime, port: u16, seconds: u64) {
    let deadline = Instant::now() + std::time::Duration::from_secs(seconds);
    while network_info(client, port)["peers"].as_u64().unwrap() == 0 {
        assert!(Instant::now() < deadline, "node on port {port} has no peer after {seconds} s");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Waits until the node on `port` has `tip` as its best block; the failure message names where it stayed.
fn wait_tip(client: &tokio::runtime::Runtime, label: &str, port: u16, tip: &Block, seconds: u64) {
    let deadline = Instant::now() + std::time::Duration::from_secs(seconds);
    let want = hash_hex(tip);
    loop {
        let info = network_info(client, port);
        if info["tip"] == want.as_str() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{label}: the node stayed at height {} (tip {}) instead of {} (tip {want}) after {seconds} s",
            info["height"],
            info["tip"],
            tip.header.height
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// How the heavier branch reaches node B.
#[derive(Clone, Copy, Debug)]
enum Reach {
    /// A holds the heavier branch when B connects (a node that was on the old branch restarts, or a new peer joins).
    OnConnect,
    /// A and B are connected and both on the old branch; the repair is submitted to A only, block by block (the 2026-12-14 repair).
    Gossip,
    /// As `Gossip`, but B never hears of the first block of the repair: it receives the next ones, whose parent it does not know.
    OrphansWithoutTheFirstBlock,
    /// As `Gossip`, but the message of the last block of the repair, the one that makes the branch heavier, never reaches B (a gossip
    /// message lost): B is connected, hears nothing more, and has to find out by itself, with the periodic status of its peer.
    MissedLastBlock,
}

/// Two real nodes on one loopback network: B ends on A's heavier branch of `k + 1` blocks with no block submitted to B.
fn adopt_the_heavier_branch(reach: Reach, k: u64, base: u16) {
    let t0 = Instant::now();
    let (keys, g) = devnet();
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let branches = fork_branches(&keys, &g, root.path(), k);
    let (a_dir, b_dir) = (root.path().join("a"), root.path().join("b"));
    let (a_ports, b_ports) = ((base + 1, base), (base + 11, base + 10));
    let top = branches.repair.last().unwrap();
    assert_eq!(top.header.height, FORK_PREFIX + k + 1);
    eprintln!("E/{reach:?} k={k}: branches built in {:.1} s", t0.elapsed().as_secs_f64());

    let (a, b) = match reach {
        Reach::OnConnect => {
            seed_node(&a_dir, &g, &[&branches.prefix, &branches.repair]);
            seed_node(&b_dir, &g, &[&branches.prefix, &branches.old]);
            let a = start_peer(&a_dir, &g, a_ports, None, None, None);
            wait_height(&client, a.rpc, FORK_PREFIX + k + 1, 60);
            let b = start_peer(&b_dir, &g, b_ports, Some(peer_multiaddr(&a_dir, base)), None, None);
            wait_height(&client, b.rpc, FORK_PREFIX + k, 60);
            (a, b)
        }
        Reach::Gossip | Reach::OrphansWithoutTheFirstBlock | Reach::MissedLastBlock => {
            seed_node(&a_dir, &g, &[&branches.prefix, &branches.old]);
            seed_node(&b_dir, &g, &[&branches.prefix, &branches.old]);
            let a = start_peer(&a_dir, &g, a_ports, None, None, None);
            wait_height(&client, a.rpc, FORK_PREFIX + k, 60);
            let mut first = 0;
            if let Reach::OrphansWithoutTheFirstBlock = reach {
                // The first block of the repair reaches A while B is not connected: it is never gossiped to B.
                assert_eq!(rpc_submit(&client, a.rpc, &branches.repair[0]), "side_chain");
                first = 1;
            }
            let b = start_peer(&b_dir, &g, b_ports, Some(peer_multiaddr(&a_dir, base)), None, None);
            wait_peers(&client, a.rpc, 30);
            wait_peers(&client, b.rpc, 30);
            // Time for the gossip mesh to form (heartbeat of one second).
            std::thread::sleep(std::time::Duration::from_secs(4));
            for (i, block) in branches.repair.iter().enumerate().skip(first) {
                let last = i == branches.repair.len() - 1;
                if last && let Reach::MissedLastBlock = reach {
                    crate::service::hooks::lose_block_gossip(&b_dir, true);
                }
                let verdict = rpc_submit(&client, a.rpc, block);
                assert_eq!(verdict, if last { "reorganised" } else { "side_chain" }, "repair block {}", i + 1);
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            if let Reach::MissedLastBlock = reach {
                // The gossip of the last block reached B and was dropped: only the periodic status of the peer can tell B about it.
                let deadline = Instant::now() + std::time::Duration::from_secs(10);
                while crate::service::hooks::served(&b_dir, "lost_block") == 0 {
                    assert!(Instant::now() < deadline, "the gossip of the last block never reached B");
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            (a, b)
        }
    };
    wait_tip(&client, &format!("{reach:?} k={k}"), b.rpc, top, 60);
    wait_tip(&client, "A keeps its branch", a.rpc, top, 5);
    same_view(&client, &format!("{reach:?} k={k}"), a.rpc, b.rpc, top.header.height, &[]);
    assert_eq!(
        header_at(&client, b.rpc, FORK_PREFIX + 1)["hash"],
        hash_hex(&branches.repair[0]),
        "B is on the repair branch from the fork"
    );
    eprintln!(
        "E/{reach:?} k={k}: B (old branch of {k}) ended on the {} blocks of A, same header and state root; whole test {:.1} s",
        k + 1,
        t0.elapsed().as_secs_f64()
    );
}

macro_rules! fork_tests {
    ($($name:ident: $reach:expr, $k:expr, $base:expr;)*) => {
        $(
            #[test]
            fn $name() {
                adopt_the_heavier_branch($reach, $k, $base);
            }
        )*
    };
}

fork_tests! {
    e2e_node_adopts_a_heavier_branch_on_connect_1: Reach::OnConnect, 1, 19_000;
    e2e_node_adopts_a_heavier_branch_on_connect_2: Reach::OnConnect, 2, 19_100;
    e2e_node_adopts_a_heavier_branch_on_connect_3: Reach::OnConnect, 3, 19_200;
    e2e_node_adopts_a_heavier_branch_on_connect_6: Reach::OnConnect, 6, 19_300;
    e2e_node_follows_a_repair_gossiped_block_by_block_1: Reach::Gossip, 1, 19_400;
    e2e_node_follows_a_repair_gossiped_block_by_block_2: Reach::Gossip, 2, 19_500;
    e2e_node_follows_a_repair_gossiped_block_by_block_3: Reach::Gossip, 3, 19_600;
    e2e_node_follows_a_repair_gossiped_block_by_block_6: Reach::Gossip, 6, 19_700;
    e2e_node_holding_orphans_fetches_the_missing_first_block_1: Reach::OrphansWithoutTheFirstBlock, 1, 19_800;
    e2e_node_holding_orphans_fetches_the_missing_first_block_2: Reach::OrphansWithoutTheFirstBlock, 2, 19_900;
    e2e_node_holding_orphans_fetches_the_missing_first_block_3: Reach::OrphansWithoutTheFirstBlock, 3, 20_000;
    e2e_node_holding_orphans_fetches_the_missing_first_block_6: Reach::OrphansWithoutTheFirstBlock, 6, 20_100;
    e2e_node_that_missed_the_reorganising_block_catches_up_1: Reach::MissedLastBlock, 1, 20_200;
    e2e_node_that_missed_the_reorganising_block_catches_up_3: Reach::MissedLastBlock, 3, 20_300;
    e2e_node_that_missed_the_reorganising_block_catches_up_6: Reach::MissedLastBlock, 6, 20_400;
    e2e_node_adopts_a_fork_of_20_blocks_on_connect: Reach::OnConnect, 20, 20_500;
    e2e_node_adopts_a_fork_of_40_blocks_on_connect: Reach::OnConnect, 40, 20_600;
    e2e_node_adopts_a_fork_of_100_blocks_on_connect: Reach::OnConnect, 100, 20_700;
    e2e_node_adopts_a_fork_of_20_blocks_gossiped_block_by_block: Reach::Gossip, 20, 20_800;
    e2e_node_that_missed_the_reorganising_block_of_a_fork_of_40_catches_up: Reach::MissedLastBlock, 40, 20_900;
}

/// What a node on a branch it cannot leave does to a peer ahead of it: `guard` is the deep-reorganisation guard of B, `k` the length of its own
/// branch (the fork depth), and the branch of A has `k + 1` blocks. Returns B, A and the directories after the ticks have gone by.
struct Standoff {
    client: tokio::runtime::Runtime,
    _a: Peer,
    b: Peer,
    a_dir: std::path::PathBuf,
    b_dir: std::path::PathBuf,
    old_tip: Block,
    top: Block,
}

fn standoff(k: u64, guard: u64, base: u16) -> (Standoff, tempfile::TempDir) {
    let (keys, g) = devnet();
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let branches = fork_branches(&keys, &g, root.path(), k);
    let (a_dir, b_dir) = (root.path().join("a"), root.path().join("b"));
    seed_node(&a_dir, &g, &[&branches.prefix, &branches.repair]);
    seed_node(&b_dir, &g, &[&branches.prefix, &branches.old]);
    let a = start_peer(&a_dir, &g, (base + 1, base), None, None, None);
    wait_height(&client, a.rpc, FORK_PREFIX + k + 1, 60);
    let b =
        start_peer_guarded(&b_dir, &g, (base + 11, base + 10), Some(peer_multiaddr(&a_dir, base)), None, None, guard);
    wait_peers(&client, b.rpc, 30);
    let (old_tip, top) = (branches.old.last().unwrap().clone(), branches.repair.last().unwrap().clone());
    (Standoff { client, _a: a, b, a_dir, b_dir, old_tip, top }, root)
}

/// Lets `ticks` sync ticks go by and returns what A was asked in that time: (headers, blocks, by hash, status).
fn requests_during(s: &Standoff, ticks: u64) -> (u64, u64, u64, u64) {
    let count = |kind: &str| crate::service::hooks::served(&s.a_dir, kind);
    let before = (count("headers"), count("blocks"), count("by_hash"), count("status"));
    std::thread::sleep(std::time::Duration::from_secs(ticks) + std::time::Duration::from_millis(500));
    (count("headers") - before.0, count("blocks") - before.1, count("by_hash") - before.2, count("status") - before.3)
}

/// A fork deeper than the guard of B (45 blocks against a guard of 30): B looks back as far as its guard allows (16, then 30 blocks), finds no
/// link, and stops. A is asked a handful of header requests once, then only for its status at every tick: no request loop, and B stays on its branch.
#[test]
fn e2e_a_fork_beyond_the_guard_is_not_followed_and_does_not_loop() {
    let t0 = Instant::now();
    let (s, _root) = standoff(45, 30, 41_000);
    // Time for the first attempt: the status on connection, then the header requests.
    std::thread::sleep(std::time::Duration::from_secs(4));
    let first = crate::service::hooks::served(&s.a_dir, "headers");
    assert!((1..=4).contains(&first), "one search for the fork point: {first} header requests");
    let (headers, blocks, by_hash, statuses) = requests_during(&s, 8);
    assert_eq!(
        (headers, blocks, by_hash),
        (0, 0, 0),
        "no further sync request while the peer and our tip are unchanged"
    );
    assert!(statuses >= 6, "the node keeps asking the status of its peer at every tick ({statuses})");
    wait_tip(&s.client, "B stays on its branch", s.b.rpc, &s.old_tip, 1);
    eprintln!(
        "E/beyond the guard: {first} header requests, then {statuses} status requests and nothing else in 8 ticks, {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

/// A fork one block deeper than the guard of B can be reached: B fetches the branch, the chain refuses the reorganisation (it waits for the
/// operator, §6.9) and B does not ask again at every tick.
#[test]
fn e2e_a_fork_deeper_than_the_guard_waits_for_the_operator_and_does_not_loop() {
    let t0 = Instant::now();
    let (s, _root) = standoff(31, 30, 41_100);
    let token = std::fs::read_to_string(s.b_dir.join("admin-token")).unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    let pending = loop {
        let pending =
            s.client.block_on(call_as(s.b.rpc, Some(token.trim()), "admin_pending_reorg", json!({}))).unwrap();
        if !pending.is_null() {
            break pending;
        }
        assert!(Instant::now() < deadline, "B never refused the deep reorganisation");
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    assert_eq!(pending["depth"], 31, "{pending}");
    wait_tip(&s.client, "B stays on its branch", s.b.rpc, &s.old_tip, 1);
    let served = |kind: &str| crate::service::hooks::served(&s.a_dir, kind);
    let first = (served("headers"), served("by_hash"));
    let (headers, blocks, by_hash, statuses) = requests_during(&s, 8);
    assert_eq!((headers, blocks, by_hash), (0, 0, 0), "the refused branch is not fetched again ({first:?} before)");
    assert!(statuses >= 6);
    wait_tip(&s.client, "B still on its branch", s.b.rpc, &s.old_tip, 1);
    // The operator confirms: B switches to the branch of A.
    let confirmed = s
        .client
        .block_on(call_as(s.b.rpc, Some(token.trim()), "admin_confirm_reorg", json!({ "tip": pending["tip"] })))
        .unwrap();
    assert_eq!(confirmed["status"], "reorganised");
    wait_tip(&s.client, "after the operator", s.b.rpc, &s.top, 20);
    eprintln!(
        "E/refused by the guard: {first:?} requests, nothing more in 8 ticks, {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

/// A peer that is lighter than B is never followed and never asked for blocks: B asks its status at every tick and nothing else.
#[test]
fn e2e_a_lighter_peer_costs_one_status_per_tick() {
    let t0 = Instant::now();
    let (keys, g) = devnet();
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let branches = fork_branches(&keys, &g, root.path(), 3);
    let (a_dir, b_dir) = (root.path().join("a"), root.path().join("b"));
    // A (lighter: the 3 blocks of the old branch) and B (heavier: 4 blocks). B must never ask A for headers or blocks; A follows B.
    seed_node(&a_dir, &g, &[&branches.prefix, &branches.old]);
    seed_node(&b_dir, &g, &[&branches.prefix, &branches.repair]);
    let base = 21_200;
    let b = start_peer(&b_dir, &g, (base + 11, base + 10), None, None, None);
    wait_height(&client, b.rpc, FORK_PREFIX + 4, 60);
    let a = start_peer(&a_dir, &g, (base + 1, base), Some(peer_multiaddr(&b_dir, base + 10)), None, None);
    wait_peers(&client, a.rpc, 30);
    wait_tip(&client, "the lighter node follows", a.rpc, branches.repair.last().unwrap(), 30);
    // Everything B was asked is what A asked it while it caught up; nothing B asks A's way for headers or blocks, and it stays quiet afterwards.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let asked = |kind: &str| crate::service::hooks::served(&a_dir, kind);
    assert_eq!(
        (asked("headers"), asked("blocks"), asked("by_hash")),
        (0, 0, 0),
        "B never asked the lighter node for blocks"
    );
    let b_before = (crate::service::hooks::served(&b_dir, "headers"), crate::service::hooks::served(&b_dir, "by_hash"));
    std::thread::sleep(std::time::Duration::from_secs(6));
    let b_after = (crate::service::hooks::served(&b_dir, "headers"), crate::service::hooks::served(&b_dir, "by_hash"));
    assert_eq!(b_before, b_after, "once A has caught up nobody asks anybody for blocks");
    drop((a, b));
    eprintln!(
        "E/lighter peer: no block request from B to A, nothing after the catch-up, {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

// ---- (W3, work) the weight of a branch is its cumulative work, not its number of blocks ----------------------------------------------------
//
// Fork choice compares cumulative work (§6.9), and with a difficulty that moves (ASERT) a branch of fewer blocks can weigh more than a longer one.
// The status a node sends carries the cumulative work of its tip (sync protocol 2), and a node follows a peer whose work is greater than its own,
// whatever the heights. These tests start the devnet genesis at 18 bits, well above its 12-bit floor, so that the timestamps of a branch change
// its work: blocks stamped a few seconds apart (early against the 120 s schedule) raise the difficulty of the next ones, blocks stamped two hours
// late lower it (half-life 3,600 s on the devnet).

/// Blocks both nodes share before the fork, on the 120 s schedule (the difficulty stays at its starting value).
const WORK_PREFIX: u64 = 20;

/// The devnet genesis with an initial difficulty of 18 bits (as the `mainnet-rules` corpus of `spec-vectors`).
fn devnet_above_floor() -> (DevnetKeys, Genesis) {
    let keys = DevnetKeys::derive().unwrap();
    let mut config = keys.genesis_config().unwrap();
    config.initial_difficulty_bits = 18 * 65_536;
    let g = genesis::build(&config).unwrap();
    (keys, g)
}

/// Timestamp of the last block of the shared prefix.
fn fork_time() -> u64 {
    ts(WORK_PREFIX, 0)
}

/// `n` blocks stamped one second apart from the fork: early against the schedule, so each block raises the difficulty of the next.
fn early_stamps(n: u64) -> Vec<u64> {
    (1..=n).map(|i| fork_time() + i).collect()
}

/// `n` blocks the first of which is two hours late, then on the 120 s schedule: the difficulty of the blocks after the first one is lower.
fn late_stamps(n: u64) -> Vec<u64> {
    (1..=n).map(|i| fork_time() + 7_200 + 120 * i).collect()
}

/// `n` blocks exactly on the 120 s schedule: whoever mines them, the work is the same.
fn on_time_stamps(n: u64) -> Vec<u64> {
    (1..=n).map(|i| fork_time() + 120 * i).collect()
}

/// The shared prefix, mined once.
fn work_prefix(keys: &DevnetKeys, g: &Genesis, root: &Path) -> Vec<Block> {
    let dir = root.join("builder-prefix");
    std::fs::create_dir_all(&dir).unwrap();
    let mut chain = open_at(&dir, Some(g));
    extend_branch(&mut chain, keys, WORK_PREFIX, 0, 0)
}

/// A branch from the end of `prefix`, mined by miner `who` at `stamps`, and the cumulative work of its tip.
fn work_branch(
    keys: &DevnetKeys,
    g: &Genesis,
    root: &Path,
    name: &str,
    prefix: &[Block],
    who: usize,
    stamps: &[u64],
) -> (Vec<Block>, ruint::aliases::U256) {
    let dir = root.join(format!("builder-{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut chain = open_at(&dir, Some(g));
    for block in prefix {
        assert!(matches!(chain.submit(block.clone(), CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    let blocks = stamps.iter().map(|t| extend(&mut chain, keys, miner(keys, who), *t)).collect();
    (blocks, chain.tip_work())
}

/// How many requests of each sync kind a node was asked: (headers, blocks, by hash).
fn block_requests(dir: &Path) -> (u64, u64, u64) {
    let count = |kind: &str| crate::service::hooks::served(dir, kind);
    (count("headers"), count("blocks"), count("by_hash"))
}

/// How the two chains of a work test are laid out and how they meet.
#[derive(Clone, Copy, Debug)]
enum Meet {
    /// A holds its branch and B restarts on its own, lighter one: they meet on connection.
    OnConnect,
    /// A and B are connected on the shared prefix, B hears no gossiped block; each gets its branch by `submit_block`. B finds out from the
    /// periodic status of A alone.
    DeafAndPeriodic,
}

/// Two nodes at the SAME height (`k` blocks after the prefix) where A's branch has more work than B's: B must adopt A's branch with no
/// block submitted to B after the connection and no new gossip.
fn adopt_a_branch_of_more_work_at_the_same_height(meet: Meet, k: u64, base: u16) {
    let t0 = Instant::now();
    let (keys, g) = devnet_above_floor();
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let prefix = work_prefix(&keys, &g, root.path());
    let (heavy, heavy_work) = work_branch(&keys, &g, root.path(), "heavy", &prefix, 1, &early_stamps(k));
    let (light, light_work) = work_branch(&keys, &g, root.path(), "light", &prefix, 2, &late_stamps(k));
    assert_eq!(heavy.len(), light.len(), "the same height");
    assert!(heavy_work > light_work, "A's branch has more work than B's at the same height");
    let (top, light_top) = (heavy.last().unwrap(), light.last().unwrap());
    assert_ne!(top.header.hash().unwrap(), light_top.header.hash().unwrap());
    eprintln!("W/{meet:?} k={k}: branches built in {:.1} s", t0.elapsed().as_secs_f64());
    let (a_dir, b_dir) = (root.path().join("a"), root.path().join("b"));
    let (a_ports, b_ports) = ((base + 1, base), (base + 11, base + 10));

    let (a, b) = match meet {
        Meet::OnConnect => {
            seed_node(&a_dir, &g, &[&prefix, &heavy]);
            seed_node(&b_dir, &g, &[&prefix, &light]);
            let a = start_peer(&a_dir, &g, a_ports, None, None, None);
            wait_height(&client, a.rpc, WORK_PREFIX + k, 60);
            let b = start_peer(&b_dir, &g, b_ports, Some(peer_multiaddr(&a_dir, base)), None, None);
            wait_height(&client, b.rpc, WORK_PREFIX + k, 60);
            (a, b)
        }
        Meet::DeafAndPeriodic => {
            seed_node(&a_dir, &g, &[&prefix]);
            seed_node(&b_dir, &g, &[&prefix]);
            let a = start_peer(&a_dir, &g, a_ports, None, None, None);
            wait_height(&client, a.rpc, WORK_PREFIX, 60);
            let b = start_peer(&b_dir, &g, b_ports, Some(peer_multiaddr(&a_dir, base)), None, None);
            wait_peers(&client, a.rpc, 30);
            wait_peers(&client, b.rpc, 30);
            crate::service::hooks::lose_block_gossip(&b_dir, true);
            // B builds its own (lighter) branch; A first hears of it and follows, then receives its own heavier branch and reorganises.
            for block in &light {
                rpc_submit(&client, b.rpc, block);
            }
            wait_tip(&client, "A follows the first blocks", a.rpc, light_top, 30);
            // B asks A for its status every second in a test. Its answers are dropped while A builds the heavy branch, so that "B has not
            // moved" is true by construction and not only when the check comes before the next answer.
            crate::service::hooks::lose_status(&b_dir, true);
            for block in &heavy {
                rpc_submit(&client, a.rpc, block);
            }
            wait_tip(&client, "A is on its heavy branch", a.rpc, top, 30);
            assert_eq!(network_info(&client, b.rpc)["tip"], hash_hex(light_top).as_str(), "B has not moved");
            crate::service::hooks::lose_status(&b_dir, false);
            (a, b)
        }
    };
    // From here nobody submits or gossips anything: B has the status of A and nothing else.
    wait_tip(&client, &format!("{meet:?} k={k}"), b.rpc, top, 60);
    wait_tip(&client, "A keeps its branch", a.rpc, top, 5);
    same_view(&client, &format!("{meet:?} k={k}"), a.rpc, b.rpc, top.header.height, &[]);
    assert_eq!(
        header_at(&client, b.rpc, WORK_PREFIX + 1)["hash"],
        hash_hex(&heavy[0]),
        "B is on A's branch from the fork"
    );
    eprintln!(
        "W/{meet:?} k={k}: B (work of its branch below A's, same height {}) ended on A's branch, same header and state root; whole test {:.1} s",
        WORK_PREFIX + k,
        t0.elapsed().as_secs_f64()
    );
}

#[test]
fn e2e_node_adopts_the_branch_of_a_peer_at_the_same_height_with_more_work_on_connect() {
    adopt_a_branch_of_more_work_at_the_same_height(Meet::OnConnect, 6, 41_300);
}

#[test]
fn e2e_node_adopts_the_branch_of_a_peer_at_the_same_height_with_more_work_on_connect_two_block_fork() {
    // The first block after a fork has the difficulty of its parent on both branches: the work differs from the second block on.
    adopt_a_branch_of_more_work_at_the_same_height(Meet::OnConnect, 2, 41_400);
}

#[test]
fn e2e_node_adopts_the_branch_of_a_peer_at_the_same_height_with_more_work_from_the_periodic_status() {
    adopt_a_branch_of_more_work_at_the_same_height(Meet::DeafAndPeriodic, 6, 41_500);
}

/// B holds MORE blocks (6) than A (4), and A's branch has more work: B follows A and goes down to A's height. A, which sees B taller but lighter,
/// never asks B for a block.
#[test]
fn e2e_node_follows_a_peer_with_fewer_blocks_and_more_work_and_ignores_a_taller_lighter_one() {
    let t0 = Instant::now();
    let (keys, g) = devnet_above_floor();
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let prefix = work_prefix(&keys, &g, root.path());
    let (heavy, heavy_work) = work_branch(&keys, &g, root.path(), "heavy", &prefix, 1, &early_stamps(4));
    let (light, light_work) = work_branch(&keys, &g, root.path(), "light", &prefix, 2, &late_stamps(6));
    assert!(light.len() > heavy.len() && heavy_work > light_work, "B has more blocks, A has more work");
    let (top, light_top) = (heavy.last().unwrap(), light.last().unwrap());
    let (a_dir, b_dir) = (root.path().join("a"), root.path().join("b"));
    seed_node(&a_dir, &g, &[&prefix, &heavy]);
    seed_node(&b_dir, &g, &[&prefix, &light]);
    let base = 21_600;
    let a = start_peer(&a_dir, &g, (base + 1, base), None, None, None);
    wait_height(&client, a.rpc, WORK_PREFIX + 4, 60);
    let b = start_peer(&b_dir, &g, (base + 11, base + 10), Some(peer_multiaddr(&a_dir, base)), None, None);
    wait_height(&client, b.rpc, WORK_PREFIX + 4, 60);
    wait_tip(&client, "B goes to the branch of A", b.rpc, top, 60);
    assert_eq!(network_info(&client, b.rpc)["height"], WORK_PREFIX + 4);
    wait_tip(&client, "A keeps its branch", a.rpc, top, 5);
    // A never asked B for headers or blocks: B was taller but lighter.
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(
        block_requests(&b_dir),
        (0, 0, 0),
        "A never fetched the taller, lighter branch of B ({:?})",
        hash_hex(light_top)
    );
    eprintln!(
        "W/fewer blocks, more work: B (6 blocks) moved to the 4 blocks of A; A asked B for no block; {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

/// Two branches of the same height and EXACTLY the same work (same timestamps, other miners): nobody switches, nobody fetches anything, and
/// the only traffic is one status request per peer per tick.
#[test]
fn e2e_a_peer_with_equal_work_causes_no_switch_and_no_request_loop() {
    let t0 = Instant::now();
    let (keys, g) = devnet_above_floor();
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let prefix = work_prefix(&keys, &g, root.path());
    let (one, work_one) = work_branch(&keys, &g, root.path(), "one", &prefix, 1, &on_time_stamps(4));
    let (two, work_two) = work_branch(&keys, &g, root.path(), "two", &prefix, 2, &on_time_stamps(4));
    assert_eq!(work_one, work_two, "equal work");
    let (a_top, b_top) = (one.last().unwrap(), two.last().unwrap());
    assert_ne!(a_top.header.hash().unwrap(), b_top.header.hash().unwrap(), "two different branches");
    let (a_dir, b_dir) = (root.path().join("a"), root.path().join("b"));
    seed_node(&a_dir, &g, &[&prefix, &one]);
    seed_node(&b_dir, &g, &[&prefix, &two]);
    let base = 21_700;
    let a = start_peer(&a_dir, &g, (base + 1, base), None, None, None);
    wait_height(&client, a.rpc, WORK_PREFIX + 4, 60);
    let b = start_peer(&b_dir, &g, (base + 11, base + 10), Some(peer_multiaddr(&a_dir, base)), None, None);
    wait_peers(&client, a.rpc, 30);
    wait_peers(&client, b.rpc, 30);
    let before = (crate::service::hooks::served(&a_dir, "status"), crate::service::hooks::served(&b_dir, "status"));
    std::thread::sleep(std::time::Duration::from_secs(8) + std::time::Duration::from_millis(500));
    let statuses = (
        crate::service::hooks::served(&a_dir, "status") - before.0,
        crate::service::hooks::served(&b_dir, "status") - before.1,
    );
    assert_eq!(
        (block_requests(&a_dir), block_requests(&b_dir)),
        ((0, 0, 0), (0, 0, 0)),
        "nobody asked for a header or a block"
    );
    assert!(
        statuses.0 >= 6 && statuses.1 >= 6,
        "each node keeps asking the status of its peer at every tick ({statuses:?})"
    );
    wait_tip(&client, "A stays", a.rpc, a_top, 1);
    wait_tip(&client, "B stays", b.rpc, b_top, 1);
    eprintln!(
        "W/equal work: no switch, no block request, {statuses:?} statuses in 8 ticks; {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

/// A peer at our height with more work, on a fork deeper than the guard of B (6 blocks against a guard of 3): B looks for the fork point as far
/// as its guard allows, finds none, and stops. It then asks only for the status at every tick: the same (peer tip, our tip) pair is not tried twice.
#[test]
fn e2e_a_same_height_peer_with_more_work_beyond_the_guard_is_not_followed_and_does_not_loop() {
    let t0 = Instant::now();
    let (keys, g) = devnet_above_floor();
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let prefix = work_prefix(&keys, &g, root.path());
    let (heavy, heavy_work) = work_branch(&keys, &g, root.path(), "heavy", &prefix, 1, &early_stamps(6));
    let (light, light_work) = work_branch(&keys, &g, root.path(), "light", &prefix, 2, &late_stamps(6));
    assert!(heavy_work > light_work);
    let (a_dir, b_dir) = (root.path().join("a"), root.path().join("b"));
    seed_node(&a_dir, &g, &[&prefix, &heavy]);
    seed_node(&b_dir, &g, &[&prefix, &light]);
    let base = 21_800;
    let a = start_peer(&a_dir, &g, (base + 1, base), None, None, None);
    wait_height(&client, a.rpc, WORK_PREFIX + 6, 60);
    let b = start_peer_guarded(&b_dir, &g, (base + 11, base + 10), Some(peer_multiaddr(&a_dir, base)), None, None, 3);
    wait_peers(&client, b.rpc, 30);
    std::thread::sleep(std::time::Duration::from_secs(4));
    let first = crate::service::hooks::served(&a_dir, "headers");
    assert!((1..=6).contains(&first), "one search for the fork point: {first} header requests");
    let before = block_requests(&a_dir);
    std::thread::sleep(std::time::Duration::from_secs(8) + std::time::Duration::from_millis(500));
    assert_eq!(block_requests(&a_dir), before, "no further sync request while the peer and our tip are unchanged");
    wait_tip(&client, "B stays on its branch", b.rpc, light.last().unwrap(), 1);
    eprintln!(
        "W/beyond the guard: {first} header requests, nothing more in 8 ticks; {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

// ---- ADR 0174: the Table Council cannot stop the chain, over real nodes ----------------------------------------------------------------

/// A transaction of the devnet, paying twice the minimum fee for its size.
fn devnet_tx(sender: Address, nonce: u64, kind: &TxKind, signers: &[(u8, &KeyPair)]) -> SignedTransaction {
    let sign = |fee| {
        let tx = Transaction { chain_id: Network::Devnet.chain_id(), sender, nonce, fee, kind: kind.clone() };
        let id = tx.id().unwrap();
        let signatures = signers.iter().map(|(i, k)| KeySignature::ed25519(*i, k.public_key(), k.sign(&id))).collect();
        SignedTransaction { tx, signatures }
    };
    sign(2 * minimum_fee(encode(&sign(0)).unwrap().len()))
}

fn account_nonce_and_balance(client: &tokio::runtime::Runtime, port: u16, address: &Address) -> (u64, u64) {
    let text = address.encode(Network::Devnet).unwrap();
    let a = client.block_on(call(port, "get_account", json!({ "address": text }))).unwrap();
    (a["nonce"].as_u64().unwrap(), a["balance"].as_u64().unwrap())
}

fn active_tables(client: &tokio::runtime::Runtime, port: u16) -> Vec<u64> {
    let registry = client.block_on(call(port, "get_table_registry", json!({}))).unwrap();
    let tables = registry["tables"].as_array().unwrap();
    tables.iter().filter(|t| t["status"] == "active").map(|t| t["table_id"].as_u64().unwrap()).collect()
}

fn wait_until(what: &str, seconds: u64, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + std::time::Duration::from_secs(seconds);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// The Table Council signs away every table, at once and with the delay, several changes falling due together. On real nodes (a
/// producer and a follower over p2p) the chain keeps one table and goes on: across the activation, after both nodes restart, and for a
/// node that syncs from genesis afterwards, all with the same header and state root.
#[test]
fn e2e_p2p_the_council_cannot_stop_the_chain_across_restart_and_resync() {
    let t0 = Instant::now();
    let (keys, g) = devnet_launch();
    let mut ids: Vec<u32> = keys.launch_genesis_config().unwrap().tables.iter().map(|t| t.table_id).collect();
    ids.sort_unstable();
    let last = *ids.last().unwrap();
    let keys = Arc::new(keys);
    let root = tempfile::tempdir().unwrap();
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let base: u16 = 22_000;
    let (a_dir, b_dir) = (root.path().join("producer"), root.path().join("follower"));
    let mut a = start_peer(&a_dir, &g, (base + 1, base), None, Some(Arc::clone(&keys)), None);
    wait_height(&client, a.rpc, 2, 120);
    let boot = peer_multiaddr(&a_dir, base);
    let mut b = start_peer(&b_dir, &g, (base + 11, base + 10), Some(boot.clone()), None, None);

    let send = |tx: &SignedTransaction| {
        client.block_on(call(base + 1, "send_transaction", json!({ "raw": hex::encode(encode(tx).unwrap()) })))
    };
    let council = Address::protocol_account(TABLE_COUNCIL);
    let faucet = &keys.faucet;
    send(&devnet_tx(
        faucet.address(),
        0,
        &TxKind::Transfer { to: council, amount: 10 * CYGNETS_PER_SWNM, memo: vec![] },
        &[(0, faucet)],
    ))
    .unwrap();
    wait_until("the Council to be funded", 60, || account_nonce_and_balance(&client, a.rpc, &council).1 > 0);

    let signed = |nonce, action| {
        let signers = [(0, &keys.founders[0]), (1, &keys.founders[1])];
        devnet_tx(council, nonce, &TxKind::RegistryUpdate { action }, &signers)
    };
    let deprecate = |table_id, emergency| RegistryAction::Deprecate { table_id, emergency };
    let at = client.block_on(call(a.rpc, "get_network_info", json!({}))).unwrap()["height"].as_u64().unwrap()
        + REGISTRY_ACTIVATION_DELAY
        + 300;
    let mut actions = vec![deprecate(ids[0], true), deprecate(ids[1], true)];
    actions.push(RegistryAction::Reweight { table_id: last, base_weight: u32::MAX, activation_height: at });
    actions.extend(ids[2..].iter().map(|id| deprecate(*id, false)));
    actions.push(deprecate(ids[2], true));
    let accepted = u64::try_from(actions.len()).unwrap();
    for (nonce, action) in (0..).zip(actions) {
        send(&signed(nonce, action)).unwrap();
    }
    wait_until("the Council's transactions", 120, || account_nonce_and_balance(&client, a.rpc, &council).0 == accepted);
    let pending_from = client.block_on(call(a.rpc, "get_network_info", json!({}))).unwrap()["height"].as_u64().unwrap();
    assert_eq!(
        active_tables(&client, a.rpc).len(),
        ids.len() - 3,
        "three emergency deprecations, the others still pending"
    );

    // Past every activation: the last table stays, and the chain goes on on it. The producer stamps blocks 120 s apart from a genesis
    // in the past, so it is read and then stopped before its chain reaches the wall clock.
    let after = at.max(pending_from + REGISTRY_ACTIVATION_DELAY) + 20;
    wait_height(&client, a.rpc, after, 900);
    assert_eq!(active_tables(&client, a.rpc), vec![u64::from(last)]);
    assert_eq!(header_at(&client, a.rpc, after)["table_id"].as_u64().unwrap(), u64::from(last));
    let registry = client.block_on(call(a.rpc, "get_table_registry", json!({}))).unwrap();
    let is_last = |t: &&serde_json::Value| t["table_id"].as_u64() == Some(u64::from(last));
    let kept = registry["tables"].as_array().unwrap().iter().find(is_last).unwrap();
    assert_eq!(kept["base_weight"].as_u64(), Some(u64::from(u32::MAX)), "the delayed reweight applied");

    // The last table cannot go now either. Neither transaction reaches a block.
    for emergency in [true, false] {
        let _ = send(&signed(accepted, deprecate(last, emergency)));
    }
    let tried = client.block_on(call(a.rpc, "get_network_info", json!({}))).unwrap()["height"].as_u64().unwrap();
    wait_height(&client, a.rpc, tried + 30, 300);
    assert_eq!(account_nonce_and_balance(&client, a.rpc, &council).0, accepted, "no refused transaction is included");
    assert_eq!(active_tables(&client, a.rpc), vec![u64::from(last)]);

    // Both nodes restart, the producer as a plain node: the follower ends on the same chain.
    a.stop();
    b.stop();
    let mut a = start_peer(&a_dir, &g, (base + 1, base), None, None, None);
    let top = wait_height(&client, a.rpc, tried + 30, 300);
    let mut b = start_peer(&b_dir, &g, (base + 11, base + 10), Some(boot.clone()), None, None);
    wait_height(&client, b.rpc, top, 900);
    same_view(&client, "after the restart", a.rpc, b.rpc, top, &[]);
    same_view(&client, "after the restart, at the activations", a.rpc, b.rpc, after, &[]);
    eprintln!("ADR 0174: {top} blocks, one table left, both nodes restarted, {:.1} s", t0.elapsed().as_secs_f64());

    // A node that syncs from genesis replays the skipped deprecation and agrees.
    let mut c = start_peer(&root.path().join("fresh"), &g, (base + 21, base + 20), Some(boot), None, None);
    wait_height(&client, c.rpc, top, 900);
    same_view(&client, "resync from genesis", a.rpc, c.rpc, top, &[]);
    same_view(&client, "resync, at the activations", a.rpc, c.rpc, after, &[]);
    assert_eq!(active_tables(&client, c.rpc), vec![u64::from(last)]);
    c.stop();
    b.stop();
    a.stop();

    // And the restarted producer goes on making blocks on that table.
    let mut a = start_peer(&a_dir, &g, (base + 1, base), None, Some(keys), None);
    let further = wait_height(&client, a.rpc, top + 30, 300);
    assert_eq!(header_at(&client, a.rpc, further)["table_id"].as_u64().unwrap(), u64::from(last));
    a.stop();
    eprintln!(
        "ADR 0174: resync agrees at {top}, blocks up to {further}; whole test {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}
