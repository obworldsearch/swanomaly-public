//! Review findings F1 and F3 (2026-12-19): a side block or an orphan is stored, counted and relayed only after a proof, and a failed
//! switch to a branch costs no new validation. Each test failed on the chain code before the fix (see an internal working paper).
#![cfg(feature = "devnet")]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use swanomaly_primitives::Address;
use swanomaly_primitives::block::Block;
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::params::{L_MAX, L_MIN};
use swanomaly_state::BlockError;
use swanomaly_state::genesis;
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};
use swanomaly_state::transition::TemplateRequest;

use crate::chain::{Accepted, Chain, ChainError};
use crate::db::ChainDb;
use crate::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};

const CLOCK: u64 = DEVNET_GENESIS_TIME + 10_000_000;

struct Counting {
    inner: Arc<dyn AttemptReplay>,
    calls: Arc<AtomicUsize>,
}

impl AttemptReplay for Counting {
    fn replay(&self, t: u32, v: u32, seed: &Hash, b: i64) -> Result<Replayed, ReplayError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.replay(t, v, seed, b)
    }
}

fn new_chain(keys: &DevnetKeys) -> (Chain, tempfile::TempDir) {
    let g = genesis::build(&keys.genesis_config().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    (Chain::open(ChainDb::open(dir.path()).unwrap(), Some(&g)).unwrap(), dir)
}

fn mine_on(chain: &Chain, keys: &DevnetKeys, miner: Address, timestamp: u64) -> Block {
    let req = TemplateRequest { miner, timestamp, candidates: vec![], share_payouts: vec![] };
    let assembled = chain.template(&req).unwrap();
    keys.mine(&assembled, vec![], chain.replay().as_ref()).unwrap()
}

fn chain_of(n: u64) -> (DevnetKeys, Chain, tempfile::TempDir) {
    let keys = DevnetKeys::derive().unwrap();
    let (mut chain, dir) = new_chain(&keys);
    for i in 1..=n {
        let block = mine_on(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i);
        assert!(matches!(chain.submit(block, CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    (keys, chain, dir)
}

fn counted(chain: &mut Chain) -> Arc<AtomicUsize> {
    let calls = Arc::new(AtomicUsize::new(0));
    chain.set_replay(Arc::new(Counting { inner: chain.replay(), calls: Arc::clone(&calls) }));
    calls
}

/// A copy of the honest block at `height` with a claimed difficulty and rarity chosen by the attacker.
fn forged(chain: &Chain, height: u64, difficulty: i64, rarity: i64, salt: u64) -> Block {
    let mut b = chain.block(&chain.hash_at(height).unwrap()).unwrap().unwrap();
    b.header.difficulty_bits = difficulty;
    b.header.rarity_bits = rarity;
    b.header.timestamp += salt;
    b
}

/// F1: a block that claims a huge work is refused before the node disconnects anything or validates anything again, however many
/// times the forger changes the timestamp.
#[test]
fn a_forged_side_block_forces_no_reorganisation_and_no_replay() {
    const N: u64 = 60;
    const FORK: u64 = 10;
    let (_keys, mut chain, _dir) = chain_of(N);
    let calls = counted(&mut chain);
    let (tip, root) = (chain.tip_hash(), chain.store().root());
    for salt in 1..=5u64 {
        let b = forged(&chain, FORK + 1, L_MAX, L_MAX, salt);
        let hash = b.header.hash().unwrap();
        let result = chain.submit(b, CLOCK);
        assert!(matches!(result, Err(ChainError::Invalid(BlockError::Header(_)))), "{result:?}");
        assert!(chain.header(&hash).is_none(), "a refused block is not kept");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no block was validated again");
    assert_eq!((chain.tip_hash(), chain.store().root()), (tip, root));
}

/// F3: blocks with a known parent are no longer stored on the strength of their own claims.
#[test]
fn forged_side_blocks_are_not_stored() {
    let (_keys, mut chain, _dir) = chain_of(30);
    for salt in 1..=300u64 {
        let b = forged(&chain, 11, L_MIN, L_MIN, salt);
        assert!(chain.submit(b, CLOCK).is_err(), "forged block {salt}");
    }
    assert_eq!(chain.side_count(), 0);
}

/// F1/F3: a block that has the right fields for its parent but no real work (the winning attempt does not replay) is refused with a
/// replay error, which the network layer punishes, and is not stored.
#[test]
fn a_side_block_without_the_work_it_claims_is_refused_as_a_replay_failure() {
    let (_keys, mut chain, _dir) = chain_of(30);
    let mut b = chain.block(&chain.hash_at(11).unwrap()).unwrap().unwrap();
    b.header.nonce = [0xAB; 32];
    let hash = b.header.hash().unwrap();
    let result = chain.submit(b, CLOCK);
    assert!(matches!(result, Err(ChainError::Invalid(BlockError::Replay(_) | BlockError::Ticket))), "{result:?}");
    assert!(chain.header(&hash).is_none());
}

/// F3: an orphan is checked like any block before it is kept or reported valid.
#[test]
fn orphans_need_a_proof_before_they_are_kept() {
    let (_keys, mut chain, _dir) = chain_of(5);
    for i in 0..300u32 {
        let mut b = chain.block(&chain.tip_hash()).unwrap().unwrap();
        b.header.prev_hash = [0xEE; 32];
        b.header.timestamp += u64::from(i);
        b.header.difficulty_bits = L_MAX; // a ticket that cannot meet this target
        b.header.rarity_bits = 0;
        assert!(chain.submit(b, CLOCK).is_err(), "orphan {i}");
    }
    // A free ticket (no hash bits) still has to replay.
    let mut b = chain.block(&chain.tip_hash()).unwrap().unwrap();
    b.header.prev_hash = [0xEE; 32];
    b.header.difficulty_bits = L_MAX;
    b.header.rarity_bits = L_MAX;
    assert!(matches!(chain.submit(b, CLOCK), Err(ChainError::Invalid(BlockError::Replay(_)))));
    assert_eq!(chain.orphan_count(), 0);
}

/// F1: when the last block of a heavier branch is invalid, the node goes back to its own chain without validating its own blocks again.
#[test]
fn a_failed_switch_restores_the_old_chain_without_validating_it_again() {
    let keys = DevnetKeys::derive().unwrap();
    let (mut a, _da) = new_chain(&keys);
    let (mut b, _db) = new_chain(&keys);
    for i in 1..=5u64 {
        let blk = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i);
        a.submit(blk.clone(), CLOCK).unwrap();
        b.submit(blk, CLOCK).unwrap();
    }
    for i in 6..=10u64 {
        let blk = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i);
        a.submit(blk, CLOCK).unwrap();
    }
    let other = Address::from_ed25519_public_key(&keys.founders[0].public_key());
    let mut branch = Vec::new();
    for i in 6..=10u64 {
        let blk = mine_on(&b, &keys, other, DEVNET_GENESIS_TIME + 120 * i + 7);
        b.submit(blk.clone(), CLOCK).unwrap();
        branch.push(blk);
    }
    // The eleventh block of the branch has a wrong state root but carries real work.
    let req = TemplateRequest {
        miner: other,
        timestamp: DEVNET_GENESIS_TIME + 120 * 11 + 7,
        candidates: vec![],
        share_payouts: vec![],
    };
    let mut assembled = b.template(&req).unwrap();
    assembled.template.state_root = [9; 32];
    let bad = keys.mine(&assembled, vec![], b.replay().as_ref()).unwrap();
    for blk in branch {
        assert!(matches!(a.submit(blk, CLOCK).unwrap(), Accepted::SideChain { .. }));
    }
    let calls = counted(&mut a);
    let (tip, root) = (a.tip_hash(), a.store().root());
    // Since the scratch check of side blocks (an internal working paper) this block, whose parent is a side block, is refused
    // before it is stored, with one replay to admit it and one in the scratch execution, and the old chain is never disconnected.
    let early = a.submit(bad.clone(), CLOCK);
    assert!(matches!(early, Err(ChainError::Invalid(BlockError::StateRoot))), "{early:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(a.header(&bad.header.hash().unwrap()).is_none(), "not stored");
    assert_eq!((a.tip_hash(), a.store().root()), (tip, root));
    // The failed switch itself is still reachable when the scratch check skips a block (a pruned node, a long branch): the original test, with the
    // check switched off, expects exactly what it expected before the check existed.
    a.set_scratch_check(false);
    let before = calls.load(Ordering::SeqCst);
    let result = a.submit(bad, CLOCK);
    assert!(matches!(result, Err(ChainError::Invalid(BlockError::StateRoot))), "{result:?}");
    assert_eq!((a.tip_hash(), a.store().root()), (tip, root), "the old chain is back");
    // The winning attempt of the bad block (once to admit it, once when it is connected) and of the five branch blocks that connect
    // before it; the five blocks put back are not replayed.
    assert_eq!(calls.load(Ordering::SeqCst) - before, 7);
    // The restored chain is whole: it extends.
    let next = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * 11);
    assert!(matches!(a.submit(next, CLOCK).unwrap(), Accepted::Extended { height: 11, .. }));
}

/// F1/F3: the network layer punishes a false proof, and only a false proof.
#[test]
fn only_a_false_proof_is_held_against_the_sender() {
    use crate::service::is_false_proof;
    assert!(is_false_proof(&ChainError::Invalid(BlockError::Replay("trace digest differs from the replay"))));
    assert!(is_false_proof(&ChainError::Invalid(BlockError::Ticket)));
    assert!(is_false_proof(&ChainError::Invalid(BlockError::Header("difficulty_bits"))));
    assert!(!is_false_proof(&ChainError::Invalid(BlockError::Replay("engine"))));
    assert!(!is_false_proof(&ChainError::Invalid(BlockError::StateRoot)));
    assert!(!is_false_proof(&ChainError::InvalidAncestor));
    assert!(!is_false_proof(&ChainError::DeepReorg { depth: 9 }));
}

/// F3: orphans are bounded in bytes and in count (the oldest go first) and they expire.
#[test]
fn orphans_are_bounded_in_bytes_and_expire() {
    let (_keys, a, _dir) = chain_of(12);
    let keys = DevnetKeys::derive().unwrap();
    let (mut b, _db) = new_chain(&keys);
    let blocks: Vec<Block> = (4..=12u64).map(|h| a.block(&a.hash_at(h).unwrap()).unwrap().unwrap()).collect();
    let size = swanomaly_primitives::hash::encode(&blocks[0]).unwrap().len();
    b.set_orphan_limits(100, size * 3 + size / 2);
    for blk in &blocks {
        assert!(matches!(b.submit(blk.clone(), CLOCK).unwrap(), Accepted::Orphan { .. }));
    }
    assert!(b.orphan_count() <= 3 && b.orphan_count() >= 2, "{}", b.orphan_count());
    assert!(b.orphan_bytes() <= size * 3 + size / 2);
    // Time passes: the next block that arrives clears what waited too long.
    b.set_orphan_limits(100, 1 << 20);
    let before = b.orphan_count();
    assert!(before > 0);
    let later = CLOCK + 601;
    let _ = b.submit(blocks[0].clone(), later);
    assert_eq!(b.orphan_count(), 1, "only the block that has just arrived waits");
}

/// F3: the blocks kept off the best chain are bounded; the lowest go first and the newest is always kept.
#[test]
fn side_blocks_are_bounded_and_the_lowest_go_first() {
    let keys = DevnetKeys::derive().unwrap();
    let (mut a, _da) = new_chain(&keys);
    let (mut c, _dc) = new_chain(&keys);
    for i in 1..=4u64 {
        let blk = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i);
        a.submit(blk.clone(), CLOCK).unwrap();
        c.submit(blk, CLOCK).unwrap();
    }
    let tip_a = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 600);
    a.submit(tip_a, CLOCK).unwrap();
    a.set_side_limits(3, usize::MAX);
    let mut siblings = Vec::new();
    for i in 0..6u64 {
        let other = Address::from_ed25519_public_key(&keys.founders[usize::try_from(i % 3).unwrap()].public_key());
        siblings.push(mine_on(&c, &keys, other, DEVNET_GENESIS_TIME + 601 + i));
    }
    let tip = a.tip_hash();
    for blk in &siblings {
        let out = a.submit(blk.clone(), CLOCK).unwrap();
        assert!(matches!(out, Accepted::SideChain { .. }), "{out:?}");
        assert!(a.side_count() <= 3, "{}", a.side_count());
    }
    assert_eq!(a.tip_hash(), tip);
    assert!(a.header(&siblings[5].header.hash().unwrap()).is_some(), "the newest side block is kept");
}

/// Review 2026-12-19, L4: the side blocks read back at start were counted as 0 bytes, so their byte limit started over at every restart.
#[test]
fn the_size_of_the_side_blocks_survives_a_restart() {
    let keys = DevnetKeys::derive().unwrap();
    let (mut a, dir) = new_chain(&keys);
    let mut other = new_chain(&keys).0;
    for i in 1..=2u64 {
        let blk = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i);
        a.submit(blk.clone(), CLOCK).unwrap();
        other.submit(blk, CLOCK).unwrap();
    }
    let tip = mine_on(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 360);
    a.submit(tip, CLOCK).unwrap();
    let sibling = mine_on(
        &other,
        &keys,
        Address::from_ed25519_public_key(&keys.founders[1].public_key()),
        DEVNET_GENESIS_TIME + 361,
    );
    assert!(matches!(a.submit(sibling, CLOCK).unwrap(), Accepted::SideChain { .. }));
    let (count, bytes) = (a.side_count(), a.side_bytes());
    assert!(count == 1 && bytes > 0);
    drop(a);
    let g = genesis::build(&keys.genesis_config().unwrap()).unwrap();
    let reopened = Chain::open(ChainDb::open(dir.path()).unwrap(), Some(&g)).unwrap();
    assert_eq!((reopened.side_count(), reopened.side_bytes()), (count, bytes));
}
