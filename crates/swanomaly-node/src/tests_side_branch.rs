//! Known limits L1 and L4 (an internal working paper): the fields (table, version, L, b) and the state root of a side block
//! whose parent is a side block, or a best-chain block deeper than the reorganisation guard, are checked on a scratch copy of the parent state
//! before the block is stored. The chain's own state is never touched, a node without its undo records skips the check as before, and nothing
//! that connects is refused.
#![cfg(feature = "devnet")]

use std::sync::atomic::{AtomicUsize, Ordering};

use swanomaly_primitives::Address;
use swanomaly_primitives::block::{Block, Template};
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::params::{BIT_UNIT, L_MAX, L_MIN};
use swanomaly_state::BlockError;
use swanomaly_state::genesis;
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};
use swanomaly_state::transition::TemplateRequest;

use crate::chain::{Accepted, Chain, ChainError};
use crate::db::ChainDb;
use crate::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};

const CLOCK: u64 = DEVNET_GENESIS_TIME + 10_000_000;

fn new_chain(keys: &DevnetKeys) -> (Chain, tempfile::TempDir) {
    let g = genesis::build(&keys.genesis_config().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    (Chain::open(ChainDb::open(dir.path()).unwrap(), Some(&g)).unwrap(), dir)
}

fn other_miner(keys: &DevnetKeys) -> Address {
    Address::from_ed25519_public_key(&keys.founders[1].public_key())
}

/// A block on top of the tip of `chain`, mined for real, whose template `tweak` may spoil before the work is done (so the proof is genuine).
fn mine_tweaked(
    chain: &Chain,
    keys: &DevnetKeys,
    miner: Address,
    timestamp: u64,
    tweak: impl FnOnce(&mut Template),
) -> Block {
    let req = TemplateRequest { miner, timestamp, candidates: vec![], share_payouts: vec![] };
    let mut assembled = chain.template(&req).unwrap();
    tweak(&mut assembled.template);
    keys.mine(&assembled, vec![], chain.replay().as_ref()).unwrap()
}

fn mine_on(chain: &Chain, keys: &DevnetKeys, miner: Address, timestamp: u64) -> Block {
    mine_tweaked(chain, keys, miner, timestamp, |_| {})
}

/// A claimed difficulty a quarter of a bit away from the true one (still in range, and as easy to mine).
fn wrong_difficulty(t: &mut Template) {
    t.difficulty_bits = if t.difficulty_bits >= L_MIN + BIT_UNIT / 4 {
        t.difficulty_bits - BIT_UNIT / 4
    } else {
        t.difficulty_bits + BIT_UNIT / 4
    };
    assert!((L_MIN..=L_MAX).contains(&t.difficulty_bits));
}

fn wrong_rarity(t: &mut Template) {
    t.rarity_bits += 1;
}

fn wrong_state_root(t: &mut Template) {
    t.state_root = [9; 32];
}

/// Two nodes that share the first `common` blocks; `a` goes on alone to `a_tip` (miner of the devnet, 120 s apart); `b` is the node that
/// builds the other branch (miner `other_miner`, seven seconds later at each height).
struct Fork {
    keys: DevnetKeys,
    a: Chain,
    b: Chain,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

fn fork(common: u64, a_tip: u64) -> Fork {
    let keys = DevnetKeys::derive().unwrap();
    let (mut a, da) = new_chain(&keys);
    let (mut b, db) = new_chain(&keys);
    for i in 1..=a_tip {
        let blk = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i);
        a.submit(blk.clone(), CLOCK).unwrap();
        if i <= common {
            b.submit(blk, CLOCK).unwrap();
        }
    }
    Fork { keys, a, b, _dirs: (da, db) }
}

impl Fork {
    /// The next honest block of the other branch (connected on `b`, and returned to be submitted to `a`).
    fn grow(&mut self) -> Block {
        let h = self.b.height() + 1;
        let blk = mine_on(&self.b, &self.keys, other_miner(&self.keys), DEVNET_GENESIS_TIME + 120 * h + 7);
        self.b.submit(blk.clone(), CLOCK).unwrap();
        blk
    }

    /// A block of the other branch, on top of the tip of `b`, with a spoiled template (not connected on `b`).
    fn spoiled(&self, tweak: impl FnOnce(&mut Template)) -> Block {
        let h = self.b.height() + 1;
        mine_tweaked(&self.b, &self.keys, other_miner(&self.keys), DEVNET_GENESIS_TIME + 120 * h + 7, tweak)
    }
}

fn state_of(chain: &Chain) -> (Hash, Hash, u64, usize, usize) {
    (chain.tip_hash(), chain.store().root(), chain.height(), chain.side_count(), chain.side_bytes())
}

fn refused_before_stored(f: &mut Fork, bad: Block, expect: impl Fn(&ChainError) -> bool) {
    let hash = bad.header.hash().unwrap();
    let before = state_of(&f.a);
    let result = f.a.submit(bad.clone(), CLOCK);
    assert!(matches!(&result, Err(e) if expect(e)), "{result:?}");
    assert!(f.a.header(&hash).is_none(), "a refused block is not kept");
    assert!(f.a.block(&hash).unwrap().is_none(), "nor stored");
    assert_eq!(state_of(&f.a), before, "the chain was not touched: no disconnect, no new side block");
    // It is refused again the same way, and the chain still extends.
    assert!(f.a.submit(bad, CLOCK).is_err());
    let next = mine_on(&f.a, &f.keys, f.keys.miner_address(), DEVNET_GENESIS_TIME + 120 * (f.a.height() + 1));
    assert!(matches!(f.a.submit(next, CLOCK).unwrap(), Accepted::Extended { .. }));
}

fn is_header(e: &ChainError) -> bool {
    matches!(e, ChainError::Invalid(BlockError::Header(_)))
}

fn is_state_root(e: &ChainError) -> bool {
    matches!(e, ChainError::Invalid(BlockError::StateRoot))
}

/// (a) and (e): a block whose parent is a side block and whose fields are wrong is refused before it is stored, the old chain is untouched.
#[test]
fn a_block_on_a_side_parent_with_wrong_fields_is_refused_before_it_is_stored() {
    let mut f = fork(3, 8);
    for _ in 0..2 {
        let blk = f.grow(); // 4' and 5': honest, light
        assert!(matches!(f.a.submit(blk, CLOCK).unwrap(), Accepted::SideChain { .. }));
    }
    assert_eq!(f.a.height(), 8);
    let bad = f.spoiled(wrong_difficulty);
    assert_ne!(bad.header.difficulty_bits, f.b.expected_next().unwrap().difficulty_bits);
    refused_before_stored(&mut f, bad, is_header);
    let mut f2 = fork(3, 8);
    for _ in 0..2 {
        let blk = f2.grow();
        assert!(matches!(f2.a.submit(blk, CLOCK).unwrap(), Accepted::SideChain { .. }));
    }
    let bad = f2.spoiled(wrong_rarity);
    refused_before_stored(&mut f2, bad, is_header);
}

/// (a): a block on a side parent that has the right fields but a state root that does not come out is refused too (the whole result is
/// known on the scratch copy), with the error a state-root failure has: the network layer does not hold it against the sender.
#[test]
fn a_block_on_a_side_parent_with_a_wrong_state_root_is_refused_before_it_is_stored() {
    let mut f = fork(3, 8);
    for _ in 0..2 {
        let blk = f.grow();
        assert!(matches!(f.a.submit(blk, CLOCK).unwrap(), Accepted::SideChain { .. }));
    }
    let bad = f.spoiled(wrong_state_root);
    refused_before_stored(&mut f, bad, is_state_root);
    assert!(!crate::service::is_false_proof(&ChainError::Invalid(BlockError::StateRoot)));
}

/// (b): the same when the parent is a best-chain block deeper than the reorganisation guard.
#[test]
fn a_block_on_a_parent_deeper_than_the_guard_with_wrong_fields_is_refused_before_it_is_stored() {
    for tweak in [wrong_difficulty as fn(&mut Template), wrong_rarity] {
        let mut f = fork(3, 8);
        f.a.set_reorg_guard(2); // the parent (height 3) is 5 below the tip
        let bad = f.spoiled(tweak);
        refused_before_stored(&mut f, bad, is_header);
    }
    let mut f = fork(3, 8);
    f.a.set_reorg_guard(2);
    let bad = f.spoiled(wrong_state_root);
    refused_before_stored(&mut f, bad, is_state_root);
}

/// Before this change a block like those above was stored (and a heavier branch of such blocks set the pending flag of the guard); the
/// same blocks are still stored by the old path when the parent is a best-chain block within the guard and its undo records are there,
/// which `tests_fork_proof` covers. Here: within the guard, a wrong state root alone is not checked early (only the fields are): unchanged.
#[test]
fn a_wrong_state_root_on_a_parent_within_the_guard_is_still_left_to_the_connection() {
    let mut f = fork(3, 8);
    let bad = f.spoiled(wrong_state_root);
    let hash = bad.header.hash().unwrap();
    assert!(matches!(f.a.submit(bad, CLOCK).unwrap(), Accepted::SideChain { .. }));
    assert!(f.a.header(&hash).is_some());
}

/// (c): an honest side branch (parent a side block, fields right) is stored, and an honest heavier branch reorganises exactly as before.
#[test]
fn an_honest_side_branch_is_stored_and_an_honest_heavier_branch_reorganises() {
    let mut f = fork(2, 5);
    let mut branch = Vec::new();
    for _ in 0..4 {
        branch.push(f.grow()); // 3'..6' (6' is heavier than the main chain's 5)
    }
    for blk in &branch[..3] {
        assert!(matches!(f.a.submit(blk.clone(), CLOCK).unwrap(), Accepted::SideChain { .. }));
    }
    assert!(f.a.scratch_states() > 0, "the blocks on a side parent went through the scratch check");
    assert_eq!(f.a.height(), 5);
    let old_tip = f.a.tip_hash();
    match f.a.submit(branch[3].clone(), CLOCK).unwrap() {
        Accepted::Reorganised { height, disconnected, .. } => assert_eq!((height, disconnected.len()), (6, 3)),
        other => panic!("expected a reorganisation, got {other:?}"),
    }
    assert_ne!(f.a.tip_hash(), old_tip);
    assert_eq!((f.a.tip_hash(), f.a.store().root()), (f.b.tip_hash(), f.b.store().root()));
    // The scratch states did not leak into the real one: it extends.
    let next = mine_on(&f.a, &f.keys, f.keys.miner_address(), DEVNET_GENESIS_TIME + 120 * 7);
    assert!(matches!(f.a.submit(next, CLOCK).unwrap(), Accepted::Extended { height: 7, .. }));
}

/// (c): the same branch, deeper than the guard, is stored and waits for the operator as before.
#[test]
fn an_honest_branch_deeper_than_the_guard_is_stored_and_waits_for_the_operator() {
    let mut f = fork(1, 4);
    f.a.set_reorg_guard(2);
    let mut branch = Vec::new();
    for _ in 0..4 {
        branch.push(f.grow()); // 2'..5'
    }
    for blk in &branch[..3] {
        assert!(matches!(f.a.submit(blk.clone(), CLOCK).unwrap(), Accepted::SideChain { .. }));
    }
    assert!(f.a.scratch_states() > 0);
    assert!(matches!(f.a.submit(branch[3].clone(), CLOCK), Err(ChainError::DeepReorg { depth: 3 })));
    assert_eq!(f.a.pending_reorg(), Some((f.b.tip_hash(), 3)));
    let tip_b = f.b.tip_hash();
    assert!(matches!(f.a.confirm_reorg(&tip_b, CLOCK).unwrap(), Accepted::Reorganised { height: 5, .. }));
    assert_eq!(f.a.store().root(), f.b.store().root());
}

/// (d): a pruned node (undo records gone) skips the check and stores the block as before: for a best-chain parent within the guard (L4 as it
/// stood), for a best-chain parent deeper than the guard, and for a side parent whose fork point it can no longer read.
#[test]
fn a_pruned_node_skips_the_scratch_check_and_behaves_as_before() {
    // A side parent (stored through the old path, so no scratch state is kept for it) above a fork point whose undo records are pruned.
    let mut f = fork(3, 10);
    let blk = f.grow(); // 4', parent 3 on the best chain within the default guard
    assert!(matches!(f.a.submit(blk, CLOCK).unwrap(), Accepted::SideChain { .. }));
    assert_eq!(f.a.scratch_states(), 0);
    f.a.prune_bodies(3).unwrap(); // undo records of heights 1..=7 are gone
    let five = f.a.hash_at(5).unwrap();
    assert!(f.a.storage_mut().undo(&five).unwrap().is_none());
    f.a.set_reorg_guard(2);
    let before = state_of(&f.a);
    let bad_on_side = f.spoiled(wrong_difficulty);
    let hash = bad_on_side.header.hash().unwrap();
    assert!(matches!(f.a.submit(bad_on_side, CLOCK).unwrap(), Accepted::SideChain { .. }));
    assert!(f.a.header(&hash).is_some(), "stored as before");
    assert_eq!(f.a.scratch_states(), 0, "no scratch state could be built");
    assert_eq!((f.a.tip_hash(), f.a.store().root(), f.a.height()), (before.0, before.1, before.2));

    // A best-chain parent deeper than the guard, and one within it.
    for guard in [2u64, 720] {
        let mut g = fork(3, 10);
        g.a.prune_bodies(3).unwrap();
        g.a.set_reorg_guard(guard);
        let bad = g.spoiled(wrong_difficulty);
        let (tip, root) = (g.a.tip_hash(), g.a.store().root());
        assert!(matches!(g.a.submit(bad, CLOCK).unwrap(), Accepted::SideChain { .. }), "guard {guard}");
        assert_eq!((g.a.tip_hash(), g.a.store().root(), g.a.height()), (tip, root, 10));
    }
}

/// What the connection would accept is never refused early: a block of a side branch that is ahead of the node clock is stored (the future-time
/// rule is the connection's, and the clock moves on).
#[test]
fn a_side_block_ahead_of_the_clock_is_not_refused_early() {
    let mut f = fork(3, 8);
    let blocks: Vec<Block> = (0..3).map(|_| f.grow()).collect();
    let early = DEVNET_GENESIS_TIME + 1;
    for blk in blocks {
        assert!(matches!(f.a.submit(blk, early).unwrap(), Accepted::SideChain { .. }));
    }
}

/// Bounds: at most `MAX_SCRATCH_STATES` scratch states are kept, and a side parent more than `MAX_SCRATCH_FORWARD` blocks above the best chain
/// whose state is no longer kept is not checked early (skipped, as before) while the newest blocks still are.
#[test]
fn the_scratch_states_and_the_depth_are_bounded() {
    let mut f = fork(1, 18);
    let mut branch = Vec::new();
    for _ in 0..14 {
        branch.push(f.grow()); // 2'..15'
    }
    for blk in &branch {
        assert!(matches!(f.a.submit(blk.clone(), CLOCK).unwrap(), Accepted::SideChain { .. }));
        assert!(f.a.scratch_states() <= 4, "{}", f.a.scratch_states());
    }
    assert_eq!(f.a.side_count(), 14);
}

/// Skipping when the side parent is too far above the best chain: the states of the first blocks of a long side branch are no longer kept,
/// and a wrong block on one of them (more than `MAX_SCRATCH_FORWARD` blocks above the best chain) is stored as before, not refused.
#[test]
fn a_side_parent_too_far_from_the_best_chain_is_skipped_not_refused() {
    let mut f = fork(1, 18);
    let mut branch = Vec::new();
    for _ in 0..14 {
        branch.push(f.grow()); // 2'..15'
    }
    for blk in &branch {
        f.a.submit(blk.clone(), CLOCK).unwrap();
    }
    // Back on `b` to 11' (the eleventh block of the branch counted from height 1: ten blocks lie between it and the best chain, above the bound).
    f.b.rewind(4).unwrap();
    assert_eq!(f.b.tip_hash(), branch[9].header.hash().unwrap());
    let bad = f.spoiled(wrong_difficulty);
    let hash = bad.header.hash().unwrap();
    assert!(matches!(f.a.submit(bad, CLOCK).unwrap(), Accepted::SideChain { .. }), "skipped, as before");
    assert!(f.a.header(&hash).is_some());
    // The same mistake on the newest block (state kept) is refused.
    let mut g = fork(1, 18);
    for _ in 0..14 {
        let blk = g.grow();
        g.a.submit(blk, CLOCK).unwrap();
    }
    let bad = g.spoiled(wrong_difficulty);
    refused_before_stored(&mut g, bad, is_header);
}

/// Counts the replays, so that a test can tell a block that was executed again from one answered from memory.
struct Counting {
    inner: std::sync::Arc<dyn AttemptReplay>,
    calls: std::sync::Arc<AtomicUsize>,
}

impl AttemptReplay for Counting {
    fn replay(
        &self,
        table_id: u32,
        table_version: u32,
        seed: &Hash,
        rarity_bits: i64,
    ) -> Result<Replayed, ReplayError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.replay(table_id, table_version, seed, rarity_bits)
    }
}

/// A refused block that is sent again is answered from memory: no replay, no execution. A child of it is refused too, and neither is kept.
/// With the check switched off the node forgets what it refused.
#[test]
fn a_refused_block_sent_again_costs_no_second_execution_and_its_child_is_refused() {
    let mut f = fork(3, 8);
    for _ in 0..2 {
        let blk = f.grow();
        f.a.submit(blk, CLOCK).unwrap();
    }
    let bad = f.spoiled(wrong_state_root);
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let inner = f.a.replay();
    f.a.set_replay(std::sync::Arc::new(Counting { inner, calls: std::sync::Arc::clone(&calls) }));
    let first = f.a.submit(bad.clone(), CLOCK);
    assert!(matches!(&first, Err(e) if is_state_root(e)), "{first:?}");
    let spent = calls.load(Ordering::SeqCst);
    assert!(spent > 0, "the first time it was replayed");
    for _ in 0..3 {
        assert!(matches!(f.a.submit(bad.clone(), CLOCK), Err(ChainError::InvalidAncestor)));
    }
    let mut child = bad.clone();
    child.header.prev_hash = bad.header.hash().unwrap();
    child.header.height += 1;
    let child_hash = child.header.hash().unwrap();
    assert!(matches!(f.a.submit(child, CLOCK), Err(ChainError::InvalidAncestor)));
    assert_eq!(calls.load(Ordering::SeqCst), spent, "nothing was replayed again");
    assert!(f.a.header(&child_hash).is_none() && f.a.header(&bad.header.hash().unwrap()).is_none());
    f.a.set_scratch_check(false);
    assert!(matches!(f.a.submit(bad, CLOCK).unwrap(), Accepted::SideChain { .. }), "off: as before the check");
}

/// Before and after figures. The check switched off is the node as it was, so both are measured by one build on one machine: a first
/// synchronisation of the main chain, then the reception and the adoption of a heavier branch.
#[test]
#[ignore = "measurement: run with --ignored --nocapture"]
fn measure_the_cost_of_the_side_branch_check() {
    let mut f = fork(20, 60);
    let main: Vec<Block> = (1..=60).map(|h| f.a.block(&f.a.hash_at(h).unwrap()).unwrap().unwrap()).collect();
    let branch: Vec<Block> = (0..44).map(|_| f.grow()).collect(); // 21'..64'
    for check in [false, true, false, true] {
        let (mut node, _dir) = new_chain(&f.keys);
        node.set_scratch_check(check);
        let start = std::time::Instant::now();
        for b in &main {
            node.submit(b.clone(), CLOCK).unwrap();
        }
        let sync = start.elapsed();
        let start = std::time::Instant::now();
        for b in &branch[..40] {
            assert!(matches!(node.submit(b.clone(), CLOCK).unwrap(), Accepted::SideChain { .. }));
        }
        let side = start.elapsed();
        let start = std::time::Instant::now();
        for b in &branch[40..] {
            node.submit(b.clone(), CLOCK).unwrap();
        }
        let adopt = start.elapsed();
        assert_eq!((node.tip_hash(), node.store().root()), (f.b.tip_hash(), f.b.store().root()));
        eprintln!(
            "MEASURE check={check} sync60={sync:?} side40={side:?} adopt4={adopt:?} scratch_states={}",
            node.scratch_states()
        );
    }
}
