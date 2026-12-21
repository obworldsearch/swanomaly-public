//! Node tests: persistence across restarts, reorganisations, the RPC path and genesis files.
#![cfg(feature = "devnet")]

use rand::SeedableRng;
use rand::rngs::StdRng;
use serde_json::json;

use swanomaly_consensus::rules::minimum_fee;
use swanomaly_primitives::block::Block;
use swanomaly_primitives::hash::encode;
use swanomaly_primitives::transaction::{KeySignature, SignedTransaction, Transaction, TxKind};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::{Backend, dispatch};
use swanomaly_state::BlockError;
use swanomaly_state::Overlay;
use swanomaly_state::genesis::{self, Genesis};
use swanomaly_state::transition::TemplateRequest;

use crate::chain::{Accepted, Chain, ChainError};
use crate::db::ChainDb;
use crate::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};
use crate::genesis_file::GenesisFile;
use crate::service::{Node, Shared, produce_block, produce_block_at};

fn devnet() -> (DevnetKeys, Genesis) {
    let keys = DevnetKeys::derive().unwrap();
    let g = genesis::build(&keys.genesis_config().unwrap()).unwrap();
    (keys, g)
}

fn open(dir: &std::path::Path, g: Option<&Genesis>) -> Chain {
    Chain::open(ChainDb::open(dir).unwrap(), g).unwrap()
}

/// Mines a block on the chain's tip at `timestamp` paying `miner`.
fn mine(chain: &Chain, keys: &DevnetKeys, miner: Address, timestamp: u64, _rng: &mut StdRng) -> Block {
    let req = TemplateRequest { miner, timestamp, candidates: vec![], share_payouts: vec![] };
    let assembled = chain.template(&req).unwrap();
    keys.mine(&assembled, vec![], chain.replay().as_ref()).unwrap()
}

const CLOCK: u64 = DEVNET_GENESIS_TIME + 1_000_000;

#[test]
fn chain_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(1);
    let tip = {
        let mut chain = open(dir.path(), Some(&g));
        for i in 1..=5u64 {
            let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
            assert!(matches!(chain.submit(b, CLOCK).unwrap(), Accepted::Extended { height, .. } if height == i));
        }
        (chain.tip_hash(), chain.store().root())
    };
    let chain = open(dir.path(), None);
    assert_eq!((chain.tip_hash(), chain.store().root()), tip);
    assert_eq!(chain.height(), 5);
    let miner = Overlay::new(chain.store()).account(&keys.miner_address()).unwrap();
    assert_eq!(miner.balance, 5 * 270_000_000, "winner share of 5 blocks: 30% of the miners' 90% (ADR 0140)");
    drop(chain);

    // Another genesis is refused.
    let mut other = keys.genesis_config().unwrap();
    other.timestamp += 1;
    let other = genesis::build(&other).unwrap();
    assert!(matches!(Chain::open(ChainDb::open(dir.path()).unwrap(), Some(&other)), Err(ChainError::GenesisMismatch)));
}

/// ADR 0153 and ADR 0151 (runbook D6, D7): a chain on the mainnet applies the 1,200-second half-life and the stall relief from height 1; the
/// testnet and the devnet keep 3,600 seconds and height 1,618.
#[test]
fn each_network_applies_its_own_half_life_and_relief_height() {
    use crate::chain::network_difficulty_rules;
    use swanomaly_primitives::address::Network;
    for (network, half_life, relief_from, release_from, scale) in [
        (Network::Mainnet, 1_200, 1, 1, 4),
        (Network::Testnet, 3_600, 1_618, u64::MAX, 1),
        (Network::Devnet, 3_600, 1_618, u64::MAX, 1),
    ] {
        assert_eq!(
            network_difficulty_rules(network.chain_id()),
            (half_life, relief_from, release_from, scale),
            "{network:?}"
        );
    }
    // An unknown chain id reads the testnet's rules.
    assert_eq!(network_difficulty_rules(99), (3_600, 1_618, u64::MAX, 1));
    // A devnet chain carries them.
    let (_keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let chain = open(dir.path(), Some(&g));
    assert_eq!((chain.asert_half_life(), chain.stall_relief_from(), chain.stall_relief_scale()), (3_600, 1_618, 1));
}

/// ADR 0151: a block that is late by more than the grace is mined at a lower difficulty, every node with the rule agrees, a node
/// without it refuses the block, and inside the grace nothing changes.
#[test]
fn a_late_block_is_mined_at_a_lower_difficulty_once_the_rule_is_active() {
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(7);
    let (dir_a, dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut with_rule = open(dir_a.path(), Some(&g));
    let mut without_rule = open(dir_b.path(), Some(&g));
    with_rule.set_stall_relief_from(1);
    // The devnet starts at the minimum difficulty, which cannot fall: blocks one second apart raise it first (about 0.033 bit each).
    for i in 1..=80u64 {
        let b = mine(&with_rule, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + i, &mut rng);
        assert!(matches!(with_rule.submit(b.clone(), CLOCK).unwrap(), Accepted::Extended { .. }));
        assert!(matches!(without_rule.submit(b, CLOCK).unwrap(), Accepted::Extended { .. }));
    }
    let tip_time = DEVNET_GENESIS_TIME + 80;
    // Inside the grace: identical to the old rule.
    let normal = with_rule.expected_next().unwrap();
    assert_eq!(with_rule.expected_next_at(tip_time + 120).unwrap(), normal);
    assert_eq!(with_rule.expected_next_at(tip_time + 600).unwrap(), normal);
    // After the grace the difficulty falls with the clock, step by step.
    let one_hour = with_rule.expected_next_at(tip_time + 600 + 3_600).unwrap();
    let four_hours = with_rule.expected_next_at(tip_time + 600 + 4 * 3_600).unwrap();
    assert!(one_hour.difficulty_bits < normal.difficulty_bits);
    assert!(four_hours.difficulty_bits <= one_hour.difficulty_bits);
    assert!(normal.difficulty_bits > swanomaly_primitives::params::L_MIN, "the chain is above the floor");
    // The old rule does not move.
    assert_eq!(
        without_rule.expected_next_at(tip_time + 600 + 4 * 3_600).unwrap(),
        without_rule.expected_next().unwrap()
    );
    // A block mined late is accepted by a node with the rule and refused by a node without it.
    let late = mine(&with_rule, &keys, keys.miner_address(), tip_time + 600 + 4 * 3_600, &mut rng);
    assert_eq!(late.header.difficulty_bits, four_hours.difficulty_bits);
    assert!(matches!(
        without_rule.submit(late.clone(), CLOCK),
        Err(ChainError::Invalid(BlockError::Header("difficulty_bits")))
    ));
    assert!(matches!(with_rule.submit(late, CLOCK).unwrap(), Accepted::Extended { .. }));
}

/// Operator recovery: rewinding disconnects the last blocks, and a different block can then take their place.
#[test]
fn rewind_disconnects_the_last_blocks_and_a_replacement_is_accepted() {
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(11);
    let dir = tempfile::tempdir().unwrap();
    let mut chain = open(dir.path(), Some(&g));
    let mut hashes = Vec::new();
    for i in 1..=4u64 {
        let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        assert!(matches!(chain.submit(b, CLOCK).unwrap(), Accepted::Extended { .. }));
        hashes.push(chain.tip_hash());
    }
    chain.rewind(2).unwrap();
    assert_eq!((chain.height(), chain.tip_hash()), (2, hashes[1]));
    // A replacement at height 3 (another timestamp, so another block) is accepted.
    let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * 3 + 7, &mut rng);
    assert!(matches!(chain.submit(b, CLOCK).unwrap(), Accepted::Extended { height: 3, .. }));
    assert_ne!(chain.tip_hash(), hashes[2]);
    // Rewinding past genesis stops at genesis.
    chain.rewind(50).unwrap();
    assert_eq!(chain.height(), 0);
}

/// A block of a competing branch that does not (yet) outweigh the tip is still gossiped when it is submitted locally, so that the nodes on
/// the other branch can follow the repaired chain; an already known block is not gossiped again.
#[test]
fn a_side_chain_block_submitted_locally_is_gossiped() {
    let (keys, g) = devnet();
    let (d1, d2, d3) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut main = open(d1.path(), Some(&g));
    let mut side = open(d2.path(), Some(&g));
    let (gossip_tx, mut gossip_rx) = tokio::sync::mpsc::channel(64);
    let shared = Shared::new(Node::open(d3.path(), Some(&g)).unwrap(), Some(gossip_tx));
    let mut rng = StdRng::seed_from_u64(5);
    for i in 1..=2u64 {
        let blk = mine(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        main.submit(blk.clone(), CLOCK).unwrap();
        side.submit(blk.clone(), CLOCK).unwrap();
        shared.accept(blk, false).unwrap();
    }
    let published = |rx: &mut tokio::sync::mpsc::Receiver<swanomaly_p2p::Command>| {
        let mut n = 0;
        while let Ok(c) = rx.try_recv() {
            n += usize::from(matches!(c, swanomaly_p2p::Command::PublishBlock(_)));
        }
        n
    };
    assert_eq!(published(&mut gossip_rx), 0, "blocks that arrive by gossip are not sent back");
    // The node's own branch: a tip extension is gossiped.
    let a3 = mine(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 360, &mut rng);
    assert!(matches!(shared.accept(a3, true).unwrap(), Accepted::Extended { .. }));
    assert_eq!(published(&mut gossip_rx), 1);
    // A competing block of equal work is a side-chain block, and it is gossiped too.
    let other_miner = Address::from_ed25519_public_key(&keys.founders[0].public_key());
    let b3 = mine(&side, &keys, other_miner, DEVNET_GENESIS_TIME + 365, &mut rng);
    assert!(matches!(shared.accept(b3.clone(), true).unwrap(), Accepted::SideChain { .. }));
    assert_eq!(published(&mut gossip_rx), 1);
    // Submitting it again changes nothing and publishes nothing.
    assert_eq!(shared.accept(b3, true).unwrap(), Accepted::AlreadyKnown);
    assert_eq!(published(&mut gossip_rx), 0);
}

#[test]
fn heavier_branch_wins_and_state_follows() {
    let (keys, g) = devnet();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = open(d1.path(), Some(&g));
    let mut b = open(d2.path(), Some(&g));
    let mut rng = StdRng::seed_from_u64(2);
    for i in 1..=2u64 {
        let blk = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a.submit(blk.clone(), CLOCK).unwrap();
        b.submit(blk, CLOCK).unwrap();
    }
    // A extends with one block; B with two on a different miner.
    let other_miner = Address::from_ed25519_public_key(&keys.founders[0].public_key());
    let a3 = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 360, &mut rng);
    a.submit(a3.clone(), CLOCK).unwrap();
    let b3 = mine(&b, &keys, other_miner, DEVNET_GENESIS_TIME + 365, &mut rng);
    b.submit(b3.clone(), CLOCK).unwrap();
    let b4 = mine(&b, &keys, other_miner, DEVNET_GENESIS_TIME + 485, &mut rng);
    b.submit(b4.clone(), CLOCK).unwrap();

    // Equal work: the first seen tip stays.
    assert!(matches!(a.submit(b3, CLOCK).unwrap(), Accepted::SideChain { .. }));
    // More work: A switches and returns its disconnected block.
    match a.submit(b4, CLOCK).unwrap() {
        Accepted::Reorganised { height, disconnected, .. } => {
            assert_eq!(height, 4);
            assert_eq!(disconnected, vec![a3.clone()]);
        }
        other => panic!("expected a reorganisation, got {other:?}"),
    }
    assert_eq!(a.tip_hash(), b.tip_hash());
    assert_eq!(a.store().root(), b.store().root());
    assert_eq!(Overlay::new(a.store()).account(&keys.miner_address()).unwrap().balance, 2 * 270_000_000);
    assert_eq!(a.submit(a3, CLOCK).unwrap(), Accepted::AlreadyKnown);

    drop(a);
    let a = open(d1.path(), None);
    assert_eq!(a.tip_hash(), b.tip_hash(), "the switch is durable");
}

#[test]
fn orphans_connect_when_their_parent_arrives() {
    let (keys, g) = devnet();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = open(d1.path(), Some(&g));
    let mut b = open(d2.path(), Some(&g));
    let mut rng = StdRng::seed_from_u64(3);
    let mut blocks = Vec::new();
    for i in 1..=3u64 {
        let blk = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a.submit(blk.clone(), CLOCK).unwrap();
        blocks.push(blk);
    }
    assert!(matches!(b.submit(blocks[2].clone(), CLOCK).unwrap(), Accepted::Orphan { .. }));
    assert!(matches!(b.submit(blocks[1].clone(), CLOCK).unwrap(), Accepted::Orphan { .. }));
    let last = b.submit(blocks[0].clone(), CLOCK).unwrap();
    assert!(matches!(last, Accepted::Extended { height: 3, .. }), "{last:?}");
    assert_eq!(b.tip_hash(), a.tip_hash());
}

fn faucet_transfer(keys: &DevnetKeys, to: Address, amount: u64) -> SignedTransaction {
    let k = &keys.faucet;
    let make = |fee: u64| {
        let tx = Transaction {
            chain_id: Network::Devnet.chain_id(),
            sender: k.address(),
            nonce: 0,
            fee,
            kind: TxKind::Transfer { to, amount, memo: vec![] },
        };
        let id = tx.id().unwrap();
        SignedTransaction { tx, signatures: vec![KeySignature::ed25519(0, k.public_key(), k.sign(&id))] }
    };
    make(minimum_fee(encode(&make(0)).unwrap().len()))
}

#[test]
fn rpc_path_from_transaction_to_block() {
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None);
    let backend: &dyn Backend = &shared;
    let net = Network::Devnet;

    let info = dispatch(backend, "get_network_info", &json!({}), false).unwrap();
    assert_eq!(info["height"], 0);
    assert_eq!(info["network"], "dswnm");

    let to = Address::from_ed25519_public_key(&[77; 32]);
    let tx = faucet_transfer(&keys, to, 100_000_000);
    let raw = hex::encode(encode(&tx).unwrap());
    let sent = dispatch(backend, "send_transaction", &json!({ "raw": raw }), false).unwrap();
    assert_eq!(sent["id"], hex::encode(tx.tx.id().unwrap()));
    let again = dispatch(backend, "send_transaction", &json!({ "raw": raw }), false).unwrap_err();
    assert_eq!(again.code, swanomaly_rpc::codes::REJECTED);

    // An external miner: template over RPC, simulated attempts, submit over RPC.
    let miner = keys.miner_address().encode(net).unwrap();
    let t = dispatch(backend, "get_template", &json!({ "miner": miner }), false).unwrap();
    assert_eq!(t["height"], 1);
    let txs: Vec<SignedTransaction> =
        borsh::from_slice(&hex::decode(t["transactions"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(txs, vec![tx]);
    let mut rng = StdRng::seed_from_u64(4);
    let block = produce_block(&shared, &keys, &mut rng).unwrap();
    assert!(matches!(block, Accepted::Extended { height: 1, .. }));

    let account = dispatch(backend, "get_account", &json!({ "address": to.encode(net).unwrap() }), false).unwrap();
    assert_eq!(account["balance"], 100_000_000);
    let blk = dispatch(backend, "get_block", &json!({ "height": 1 }), false).unwrap();
    assert_eq!(blk["transactions"][0]["kind"], "transfer");
    assert_eq!(dispatch(backend, "get_network_info", &json!({}), false).unwrap()["mempool_transactions"], 0);

    // Submitting the same block again is reported, not an error.
    let raw_block = blk["raw"].as_str().unwrap();
    let again = dispatch(backend, "submit_block", &json!({ "raw": raw_block }), false).unwrap();
    assert_eq!(again["status"], "already_known");

    // Metrics: public chain facts and acceptance counts only (deploy/monitoring).
    let text = crate::metrics::render(&shared);
    assert!(text.contains("swanomaly_node_chain_height 1\n"), "{text}");
    assert!(text.contains("swanomaly_node_blocks_accepted_total{kind=\"extended\"} 1\n"), "{text}");
    assert!(text.contains("swanomaly_node_blocks_accepted_total{kind=\"already_known\"} 1\n"), "{text}");
    assert!(text.contains("swanomaly_node_mempool_transactions 0\n"), "{text}");

    let registry = dispatch(backend, "get_table_registry", &json!({}), false).unwrap();
    assert_eq!(registry["tables"].as_array().unwrap().len(), 228);
    let draw = dispatch(backend, "get_draw", &json!({}), false).unwrap();
    assert_eq!(draw["active_tables"], 228);
    let diff = dispatch(backend, "get_difficulty", &json!({}), false).unwrap();
    assert_eq!(diff["height"], 2);
}

#[test]
fn genesis_file_round_trip() {
    let (keys, g) = devnet();
    let file = GenesisFile::from_config(&keys.genesis_config().unwrap());
    let text = serde_json::to_string_pretty(&file).unwrap();
    let back: GenesisFile = serde_json::from_str(&text).unwrap();
    let rebuilt = genesis::build(&back.to_config().unwrap()).unwrap();
    assert_eq!(rebuilt.hash, g.hash);
    let mut broken = back;
    broken.tables[0].manifest_hash = "zz".into();
    assert!(broken.to_config().is_err());
}

#[test]
fn deep_reorganisations_wait_for_the_operator() {
    let (keys, g) = devnet();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = open(d1.path(), Some(&g));
    let mut b = open(d2.path(), Some(&g));
    a.set_reorg_guard(2);
    let mut rng = StdRng::seed_from_u64(9);
    for i in 1..=3u64 {
        let blk = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a.submit(blk, CLOCK).unwrap();
    }
    let other = Address::from_ed25519_public_key(&keys.founders[1].public_key());
    let mut branch = Vec::new();
    for i in 1..=4u64 {
        let blk = mine(&b, &keys, other, DEVNET_GENESIS_TIME + 120 * i + 7, &mut rng);
        b.submit(blk.clone(), CLOCK).unwrap();
        branch.push(blk);
    }
    for blk in &branch[..3] {
        assert!(matches!(a.submit(blk.clone(), CLOCK).unwrap(), Accepted::SideChain { .. }));
    }
    // The fourth block makes the branch heavier, but switching would disconnect three blocks.
    assert!(matches!(a.submit(branch[3].clone(), CLOCK), Err(ChainError::DeepReorg { depth: 3 })));
    let tip_b = b.tip_hash();
    assert_eq!(a.pending_reorg(), Some((tip_b, 3)));
    assert_eq!(a.height(), 3);
    assert!(matches!(a.confirm_reorg(&[1; 32], CLOCK), Err(ChainError::NoPendingReorg)));
    match a.confirm_reorg(&tip_b, CLOCK).unwrap() {
        Accepted::Reorganised { height, disconnected, .. } => assert_eq!((height, disconnected.len()), (4, 3)),
        other => panic!("expected a reorganisation, got {other:?}"),
    }
    assert_eq!((a.tip_hash(), a.store().root()), (tip_b, b.store().root()));
    assert_eq!(a.pending_reorg(), None);
}

/// Review 2026-12-19, M3: a pending deep reorganisation was never cleared when the chain moved on, and the confirmation did not compare the work
/// again: after a partition healed in favour of the main chain, confirming the old entry would have disconnected more than the guard of the now
/// heavier chain. The confirmation is refused, and forgotten, once its branch is no longer heavier than the tip.
#[test]
fn a_pending_deep_reorganisation_cannot_be_confirmed_once_the_main_chain_is_heavier() {
    let (keys, g) = devnet();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = open(d1.path(), Some(&g));
    let mut b = open(d2.path(), Some(&g));
    a.set_reorg_guard(2);
    let mut rng = StdRng::seed_from_u64(9);
    for i in 1..=3u64 {
        let blk = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a.submit(blk, CLOCK).unwrap();
    }
    let other = Address::from_ed25519_public_key(&keys.founders[1].public_key());
    let mut branch = Vec::new();
    for i in 1..=4u64 {
        let blk = mine(&b, &keys, other, DEVNET_GENESIS_TIME + 120 * i + 7, &mut rng);
        b.submit(blk.clone(), CLOCK).unwrap();
        branch.push(blk);
    }
    for blk in &branch[..3] {
        a.submit(blk.clone(), CLOCK).unwrap();
    }
    assert!(matches!(a.submit(branch[3].clone(), CLOCK), Err(ChainError::DeepReorg { depth: 3 })));
    let tip_b = b.tip_hash();
    assert!(a.pending_reorg().is_some());
    // The main chain of A grows by three blocks: it is now heavier than the pending branch.
    for i in 4..=6u64 {
        let blk = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a.submit(blk, CLOCK).unwrap();
    }
    let tip_a = a.tip_hash();
    assert!(matches!(a.confirm_reorg(&tip_b, CLOCK), Err(ChainError::NoPendingReorg)), "a branch that is no longer heavier is not confirmed");
    assert_eq!(a.tip_hash(), tip_a, "the chain was not touched");
    assert_eq!(a.pending_reorg(), None, "and the stale entry is forgotten");
}

#[test]
fn snapshots_verify_and_pruning_drops_old_bodies() {
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let mut chain = open(dir.path(), Some(&g));
    let mut rng = StdRng::seed_from_u64(11);
    for i in 1..=5u64 {
        let blk = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        chain.submit(blk, CLOCK).unwrap();
    }
    let snap = crate::snapshot::Snapshot::of(&chain);
    assert_eq!(snap.verify().unwrap().root(), chain.tip().state_root);
    let path = snap.write(&dir.path().join("snapshots")).unwrap();
    let mut back = crate::snapshot::Snapshot::read(&path).unwrap();
    assert_eq!(back, snap);
    back.entries.pop();
    assert!(matches!(back.verify(), Err(crate::snapshot::SnapshotError::RootMismatch)));

    chain.prune_bodies(3).unwrap();
    for h in 1..=2 {
        assert!(chain.block(&chain.hash_at(h).unwrap()).unwrap().is_none(), "body {h} pruned");
    }
    for h in 3..=5 {
        assert!(chain.block(&chain.hash_at(h).unwrap()).unwrap().is_some(), "body {h} kept");
    }
    assert!(chain.header(&chain.hash_at(1).unwrap()).is_some(), "headers stay");
    drop(chain);
    assert_eq!(open(dir.path(), None).height(), 5, "a pruned node restarts");
}

/// Fast sync at the database level (§6.18): a fresh node installs another node's headers and
/// snapshot, opens on its tip and validates the next block like any other.
#[test]
fn a_fast_synced_node_continues_from_the_snapshot() {
    let (keys, g) = devnet();
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = open(da.path(), Some(&g));
    let mut rng = StdRng::seed_from_u64(21);
    for i in 1..=6u64 {
        let blk = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a.submit(blk, CLOCK).unwrap();
    }
    let snap = crate::snapshot::Snapshot::of(&a);
    let headers: Vec<_> = (1..=6)
        .map(|h| {
            let hash = a.hash_at(h).unwrap();
            (hash, a.header(&hash).unwrap().clone())
        })
        .collect();
    let next = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * 7, &mut rng);

    drop(open(db.path(), Some(&g)));
    let fresh = ChainDb::open(db.path()).unwrap();
    fresh.install_snapshot(&headers, &snap.entries.iter().cloned().collect()).unwrap();
    assert_eq!(fresh.snapshot_base().unwrap(), Some(6));
    drop(fresh);

    let mut b = open(db.path(), Some(&g));
    assert_eq!((b.height(), b.tip_hash()), (6, a.tip_hash()));
    assert_eq!(b.store().root(), a.tip().state_root);
    assert!(b.block(&b.hash_at(3).unwrap()).unwrap().is_none(), "no bodies below the snapshot");
    assert!(matches!(b.submit(next.clone(), CLOCK), Ok(Accepted::Extended { height: 7, .. })));
    assert!(matches!(a.submit(next, CLOCK), Ok(Accepted::Extended { height: 7, .. })));
    assert_eq!(b.store().root(), a.store().root(), "same state after the next block");
    drop(b);
    assert_eq!(open(db.path(), None).height(), 7, "a fast-synced node restarts");
}

#[test]
fn compact_blocks_rebuild_from_the_mempool() {
    use crate::compact::{CompactBlock, Gossip, decode_gossip, encode_gossip, short_id};
    let (keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let mut chain = open(dir.path(), Some(&g));
    let to = Address::from_ed25519_public_key(&[5; 32]);
    let tx = faucet_transfer(&keys, to, 1_000);
    let req = TemplateRequest {
        miner: keys.miner_address(),
        timestamp: DEVNET_GENESIS_TIME + 120,
        candidates: vec![tx.clone()],
        share_payouts: vec![],
    };
    let block = keys.mine(&chain.template(&req).unwrap(), vec![], chain.replay().as_ref()).unwrap();
    assert_eq!(block.body.transactions.len(), 1);

    let gossip = encode_gossip(&block);
    assert!(gossip.len() < encode(&block).unwrap().len(), "compact form is smaller");
    let Some(Gossip::Compact(compact)) = decode_gossip(&gossip) else { panic!("compact gossip") };
    assert_eq!(compact, CompactBlock::of(&block));
    // Rebuilt from a pool that has the transaction; missing without it.
    let pool = |s: &[u8; 8]| (*s == short_id(&tx)).then(|| tx.clone());
    assert_eq!(compact.rebuild(pool), Some(block.clone()));
    assert_eq!(compact.rebuild(|_| None), None);
    // A colliding short id with another transaction fails the tx_root check.
    let other = faucet_transfer(&keys, to, 2_000);
    assert_eq!(compact.rebuild(|_| Some(other.clone())), None);
    assert!(matches!(chain.submit(compact.rebuild(pool).unwrap(), CLOCK), Ok(Accepted::Extended { .. })));
    assert_eq!(decode_gossip(&[9, 1, 2]), None, "unknown kind byte");
}

/// A compact block names its transactions by 8-byte ids, and gossip lets it carry about 275,000 of them: the same id repeated made the node clone
/// the pooled transaction that many times (about 1.5 GB for a hybrid one) and hash them all, under the node lock and before any check of the
/// header (H2 of the 2026-12-19 node review). A block never holds one transaction twice, and never more than a block can hold.
#[test]
fn a_compact_block_that_repeats_an_id_or_names_too_many_is_refused_before_any_lookup() {
    use crate::compact::{CompactBlock, short_id};
    use std::cell::Cell;
    let (keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let chain = open(dir.path(), Some(&g));
    let to = Address::from_ed25519_public_key(&[5; 32]);
    let tx = faucet_transfer(&keys, to, 1_000);
    let req = TemplateRequest {
        miner: keys.miner_address(),
        timestamp: DEVNET_GENESIS_TIME + 120,
        candidates: vec![tx.clone()],
        share_payouts: vec![],
    };
    let block = keys.mine(&chain.template(&req).unwrap(), vec![], chain.replay().as_ref()).unwrap();
    let mut compact = CompactBlock::of(&block);
    let id = short_id(&tx);

    let calls = Cell::new(0usize);
    let pool = |s: &[u8; 8]| {
        calls.set(calls.get() + 1);
        (*s == id).then(|| tx.clone())
    };
    compact.short_ids = vec![id; 270_000];
    assert_eq!(compact.rebuild(pool), None);
    assert!(calls.get() <= 1, "a repeated id must not be looked up {} times", calls.get());

    calls.set(0);
    compact.short_ids = (0..270_000u32).map(|i| { let mut s = [0u8; 8]; s[..4].copy_from_slice(&i.to_be_bytes()); s }).collect();
    assert_eq!(compact.rebuild(pool), None);
    assert_eq!(calls.get(), 0, "a list longer than a block can hold is refused before any lookup");
}

/// A peer answers our status request with blocks we never asked for. Those blocks used to be accepted with their errors only logged: a forged one
/// cost a check, or a whole replay, and the sender was never banned (H1 of the 2026-12-19 node review). A block that shows false work now bans.
#[tokio::test]
async fn a_peer_that_answers_with_blocks_showing_false_work_is_banned() {
    use crate::service::{NetState, on_response};
    use swanomaly_p2p::{Command, PeerId, SyncResponse};
    let (keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None);
    let mut block = {
        let node = shared.lock().unwrap();
        let req = TemplateRequest {
            miner: keys.miner_address(),
            timestamp: DEVNET_GENESIS_TIME + 120,
            candidates: vec![],
            share_payouts: vec![],
        };
        keys.mine(&node.chain.template(&req).unwrap(), vec![], node.chain.replay().as_ref()).unwrap()
    };
    // The same block with another parent and a digest that is not its own: the work it shows is false.
    block.header.prev_hash = [9u8; 32];
    block.header.trace_digest = [8u8; 32];
    let (commands, mut sent) = tokio::sync::mpsc::channel(16);
    let (mut net, peer) = (NetState::default(), PeerId::random());
    on_response(&shared, &commands, &mut net, peer, SyncResponse::Blocks(vec![encode(&block).unwrap()])).await;
    let mut banned = false;
    while let Ok(command) = sent.try_recv() {
        banned |= matches!(command, Command::Ban(p) if p == peer);
    }
    assert!(banned, "the sender of a block with false work is banned");
}

/// Drill of 2026-12-20: a node syncing from genesis with a fast-synced peer (which holds no early bodies) among its peers asked that peer for one
/// body batch in every few and lost each one for the body timeout (137 blocks not downloaded in ten minutes). A peer that sends no body of those
/// asked is now put aside, what was asked of it goes back to the queue at once, and the next batches go to the other peers.
#[tokio::test]
async fn a_peer_that_holds_no_bodies_is_put_aside_and_its_batch_asked_again() {
    use crate::service::{NetState, on_response};
    use swanomaly_p2p::{PeerId, SyncResponse};
    let (_keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None);
    let (commands, _sent) = tokio::sync::mpsc::channel(64);
    let (mut net, pruned, healthy) = (NetState::default(), PeerId::random(), PeerId::random());
    net.test_add_peer(pruned);
    net.test_add_peer(healthy);
    net.test_request(1, [1u8; 32], pruned);
    net.test_request(2, [2u8; 32], pruned);
    net.test_request(3, [3u8; 32], healthy);
    on_response(&shared, &commands, &mut net, pruned, SyncResponse::Blocks(vec![])).await;
    let (cold, _queued, _in_flight, ask) = net.test_state(pruned);
    assert!(cold, "the peer that sent no body is put aside");
    assert_eq!(ask, vec![healthy], "the next batches go to the other peer only");
    // Its two hashes went back to the queue and were handed to the healthy peer at once: nothing is left waiting on the pruned peer.
    let (_, queued, in_flight, _) = net.test_state(healthy);
    assert_eq!(queued + in_flight, 3, "no hash was lost");
    // With no other peer to ask, nothing changes: the batch stays with its peer until the body timeout (asking the same peer again at once would
    // only be refused when it is throttling us; the full-sync test of the node lost 6 % of its speed when it did).
    let (mut alone, only) = (NetState::default(), PeerId::random());
    alone.test_add_peer(only);
    alone.test_request(1, [1u8; 32], only);
    on_response(&shared, &commands, &mut alone, only, SyncResponse::Blocks(vec![])).await;
    let (cold, queued, in_flight, ask) = alone.test_state(only);
    assert!(!cold && queued == 0 && in_flight == 1 && ask == vec![only]);
}

/// Review 2026-12-19, M4: a peer could ask for blocks, headers or snapshot pieces as fast as it liked, each answer reading the database under the
/// node lock. A peer has a budget; above it the answer is empty, and a peer that goes on is banned. A peer that stays within it is never refused.
#[test]
fn a_peer_that_asks_for_more_than_its_budget_is_refused_and_then_banned() {
    use crate::service::{Admission, PeerBudgets};
    use std::time::{Duration, Instant};
    use swanomaly_p2p::PeerId;
    let (greedy, honest) = (PeerId::random(), PeerId::random());
    let mut budgets = PeerBudgets::default();
    let start = Instant::now();
    // An honest sync: a batch of 32 blocks (cost 36) every second, for a minute.
    for s in 0..60 {
        assert_eq!(budgets.admit(honest, 36, start + Duration::from_secs(s)), Admission::Serve, "second {s}");
    }
    // A peer that asks for 32 blocks a thousand times in one instant: the burst is served, then refused, then banned.
    let (mut served, mut refused, mut banned) = (0, 0, false);
    for _ in 0..1000 {
        match budgets.admit(greedy, 36, start) {
            Admission::Serve => served += 1,
            Admission::Refuse => refused += 1,
            Admission::Ban => {
                banned = true;
                break;
            }
        }
    }
    assert!((4..=6).contains(&served), "the burst is a few batches, served {served}");
    assert!(refused > 100 && banned);
    // Status is always answered, whatever the budget.
    assert_eq!(budgets.admit(greedy, 1, start), Admission::Serve);
    // A refusal is forgotten once the peer is served again after a pause.
    let later = start + Duration::from_secs(30);
    assert_eq!(budgets.admit(greedy, 36, later), Admission::Serve);
}

/// Review 2026-12-19, M2: a peer that sends, for a hash we asked for, a body that does not go with the header (here a transaction the header's
/// `tx_root` does not commit to) made the sync start over and was never held to it: it could do it at every attempt. The sender of the body is
/// known and banned when the block is refused for its content.
#[tokio::test]
async fn a_peer_that_sends_a_body_that_does_not_match_its_header_is_banned() {
    use crate::service::{NetState, connect_ready};
    use swanomaly_p2p::PeerId;
    let (keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None);
    let mut block = {
        let node = shared.lock().unwrap();
        let req = TemplateRequest {
            miner: keys.miner_address(),
            timestamp: DEVNET_GENESIS_TIME + 120,
            candidates: vec![],
            share_payouts: vec![],
        };
        keys.mine(&node.chain.template(&req).unwrap(), vec![], node.chain.replay().as_ref()).unwrap()
    };
    // The header is the real one; the body carries a transaction it does not commit to.
    block.body.transactions.push(faucet_transfer(&keys, Address::from_ed25519_public_key(&[5; 32]), 1_000));
    let (mut net, peer) = (NetState::default(), PeerId::random());
    net.received.insert(1, (block, peer));
    assert_eq!(connect_ready(&shared, &mut net), Some(peer), "the sender of the bad body is named");
    assert!(net.idle(), "and the sync starts over");
}

/// Gate G2 end to end, public replay (ADR 0139): the devnet draws ATM-11, the miner runs real Lorenz-96 attempts with the reference
/// engine, a share and a block go to the node in the clear, the node replays both with the same simulator and accepts them, and the
/// next template pays the share. Refusals: a nonce that does not lead to the stated trace digest, and a non-winning ticket.
#[test]
#[allow(clippy::too_many_lines, reason = "one end-to-end scenario, kept together")]
fn a_real_atm11_block_and_share_are_replayed_and_accepted() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use miner_core::{Stats, Work, assemble, engine_for, search_with_shares, share_of};
    use rand::RngExt;
    use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_block};
    use swanomaly_tsf::{Outcome, Simulator};
    use table_atm_11_v1::{Atm11, CHECKPOINTS};

    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let keys = Arc::new(keys);
    let (gossip_tx, mut gossip_rx) = tokio::sync::mpsc::channel(64);
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), Some(gossip_tx)).with_devnet(Arc::clone(&keys));
    // This test builds a template at each of the blocks that lead to ATM-11: the budget of builds is out of the way.
    shared.set_template_budget(1_000_000, std::time::Duration::from_millis(1));
    let backend: &dyn Backend = &shared;
    let miner = keys.miner_address();
    let mut rng = StdRng::seed_from_u64(11);
    let mut info = backend.template(miner).unwrap();
    let mut produced = 0u32;
    while (info.template.table_id, info.template.table_version) != (Atm11::TABLE_ID, Atm11::VERSION) {
        // On the 120 s schedule, so L stays at L_MIN whatever the wall clock says (deterministic draw). The stand-in engine of the
        // unit tests mines the blocks that lead to the ATM-11 height.
        produce_block_at(&shared, &keys, &mut rng, DEVNET_GENESIS_TIME + 120 * u64::from(produced + 1)).unwrap();
        produced += 1;
        assert!(produced < 5_000, "ATM-11 is drawn about once every 220 blocks");
        info = backend.template(miner).unwrap();
    }
    // From here the node replays with the real reference simulators.
    shared.use_replay(Arc::new(crate::replay::ReferenceReplay));
    let work = Work {
        template_hash: info.template.hash().unwrap(),
        template: info.template.clone(),
        transactions: info.transactions.clone(),
        share_payouts: info.share_payouts.clone(),
    };

    // Real attempts on every core until one meets S >= Cal(b) and the hash target; shares met on the way go to the node.
    let stop = AtomicBool::new(false);
    let stats = Stats::default();
    let found_shares = std::sync::Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, std::num::NonZero::get).min(16);
    let on_share = |w: miner_core::Winning| found_shares.lock().unwrap().push(w);
    let winning = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut engine = engine_for(Atm11::TABLE_ID, Atm11::VERSION).unwrap();
                    let found = search_with_shares(&work, engine.as_mut(), 4, &stop, &stats, Some(&on_share)).unwrap();
                    if found.is_some() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    found
                })
            })
            .collect();
        workers.into_iter().find_map(|w| w.join().unwrap()).unwrap()
    });
    let block = assemble(&work, &winning);

    // Refusals. A nonce that does not lead to the stated trace digest: the ticket passes, the replay does not.
    let mut bad = block.clone();
    bad.header.nonce[0] ^= 1;
    let e = backend.submit_block(bad).unwrap_err();
    assert!(e.message.contains("trace digest"), "{}", e.message);
    // An honest attempt whose ticket misses the hash target.
    let loser = loop {
        let mut nonce = [0u8; 32];
        rng.fill(&mut nonce);
        let mut outcome = Outcome::<CHECKPOINTS>::default();
        Atm11::run(&attempt_seed(&work.template_hash, &nonce), &mut outcome).unwrap();
        let ld = outcome.trace_digest();
        if !ticket_wins_block(
            &ticket(&ld, &work.template_hash),
            work.template.difficulty_bits,
            work.template.rarity_bits,
        ) {
            break miner_core::Winning { trace_digest: ld, nonce };
        }
    };
    let e = backend.submit_block(assemble(&work, &loser)).unwrap_err();
    assert!(e.message.contains("ticket"), "{}", e.message);

    // A share found on the way: the node replays it, keeps it, and refuses the same share twice and a forged one.
    let found = found_shares.lock().unwrap().first().copied();
    let second = found_shares.lock().unwrap().get(1).copied();
    // Blocks produced on the way were published by the stand-in miner helper; only the share messages are counted from here.
    while gossip_rx.try_recv().is_ok() {}
    let published_shares = |rx: &mut tokio::sync::mpsc::Receiver<swanomaly_p2p::Command>| {
        let mut n = 0;
        while let Ok(c) = rx.try_recv() {
            n += usize::from(matches!(c, swanomaly_p2p::Command::PublishShare(_)));
        }
        n
    };
    if let Some(w) = found {
        let leaf = share_of(&work, &w);
        assert_eq!(backend.submit_share(leaf.clone()).unwrap().1, "kept");
        // A share of our own RPC is published once; the same share again is only "already known" and is not published again.
        assert_eq!(published_shares(&mut gossip_rx), 1);
        assert_eq!(backend.submit_share(leaf.clone()).unwrap().1, "already_known");
        assert_eq!(published_shares(&mut gossip_rx), 0);
        let mut forged = leaf.clone();
        forged.nonce[0] ^= 1;
        assert!(backend.submit_share(forged).is_err());
        // A share that came from the network is kept but not published by the node (the swarm relays it): no duplicate publish.
        if let Some(w2) = second {
            let leaf2 = share_of(&work, &w2);
            assert!(matches!(shared.take_share_with(leaf2, false), Ok(crate::service::ShareStatus::Kept { .. })));
            assert_eq!(published_shares(&mut gossip_rx), 0);
        }
    }

    let (hash, submitted) = backend.submit_block(block).unwrap();
    assert_eq!(submitted, "extended");
    let tip = dispatch(backend, "get_header", &json!({}), false).unwrap();
    assert_eq!(tip["header"]["hash"], hex::encode(hash));
    assert_eq!(tip["header"]["table_id"], Atm11::TABLE_ID);
    assert_eq!(tip["header"]["nonce"], hex::encode(winning.nonce));
    if found.is_some() {
        // The round this block closed had the share(s) kept above (one by RPC, a second from the network when one was found): the next template pays them.
        assert_eq!(backend.template(miner).unwrap().share_payouts.len(), 1 + usize::from(second.is_some()));
    }
    assert!(stats.attempts.load(Ordering::Relaxed) > 0);
    eprintln!(
        "ATM-11 drawn after {produced} blocks; {} real attempts on {threads} threads",
        stats.attempts.load(Ordering::Relaxed)
    );
}

#[test]
fn the_state_tree_is_read_from_disk_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(31);
    // A new database writes its tree with the genesis and every block (ADR 0031).
    let root = {
        let mut chain = open(dir.path(), Some(&g));
        assert!(chain.store().is_backed());
        for i in 1..=6u64 {
            let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
            chain.submit(b, CLOCK).unwrap();
        }
        chain.store().root()
    };
    {
        let db = ChainDb::open(dir.path()).unwrap();
        let (_, version) = db.tree().unwrap().expect("persisted tree");
        assert_eq!(version, 6, "genesis is version 0, one version per block");
    }
    // Restart: the tree is read from disk, not rebuilt (its version continues), and proofs work.
    let mut chain = open(dir.path(), None);
    assert!(chain.store().is_backed() && !chain.store().rebuilt());
    assert_eq!((chain.store().root(), chain.store().version()), (root, Some(6)));
    let key = swanomaly_state::StateKey::account(&keys.miner_address());
    let (value, proof) = chain.store().prove(&key).unwrap();
    assert!(proof.verify(&root, &key.hash(), value.as_ref().map(|v| swanomaly_state::jmt::value_hash(v)).as_ref()));
    // Blocks keep connecting on top of the persisted tree.
    let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * 7, &mut rng);
    chain.submit(b, CLOCK).unwrap();
    let root7 = chain.store().root();
    drop(chain);
    let chain = open(dir.path(), None);
    assert_eq!((chain.store().root(), chain.store().version()), (root7, Some(7)));
    drop(chain);

    // An older database without a tree gets it built once and written.
    ChainDb::open(dir.path()).unwrap().invalidate_tree().unwrap();
    let chain = open(dir.path(), None);
    assert_eq!(chain.store().root(), root7);
    drop(chain);
    assert_eq!(ChainDb::open(dir.path()).unwrap().tree().unwrap().map(|(_, v)| v), Some(0));
    let chain = open(dir.path(), None);
    assert!(chain.store().is_backed() && chain.store().root() == root7);
}

#[test]
fn a_reorganisation_rolls_the_persisted_tree_back() {
    let (keys, g) = devnet();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = open(d1.path(), Some(&g));
    let mut b = open(d2.path(), Some(&g));
    let mut rng = StdRng::seed_from_u64(32);
    let first = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120, &mut rng);
    a.submit(first.clone(), CLOCK).unwrap();
    b.submit(first, CLOCK).unwrap();
    let other_miner = Address::from_ed25519_public_key(&keys.founders[1].public_key());
    let a2 = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 240, &mut rng);
    a.submit(a2, CLOCK).unwrap();
    for i in 2..=3u64 {
        let blk = mine(&b, &keys, other_miner, DEVNET_GENESIS_TIME + 120 * i + 5, &mut rng);
        b.submit(blk.clone(), CLOCK).unwrap();
        a.submit(blk, CLOCK).unwrap();
    }
    assert_eq!((a.tip_hash(), a.store().root()), (b.tip_hash(), b.store().root()));
    drop(a);
    // The reopened node reads a tree that followed the reorganisation.
    let a = open(d1.path(), None);
    assert!(a.store().is_backed() && !a.store().rebuilt());
    assert_eq!((a.tip_hash(), a.store().root()), (b.tip_hash(), b.store().root()));
}

/// Review 2026-12-19, H4 (b): `get_balance_at` read the undo record of every block above the height asked, under the node lock, for an address
/// that never transacted: the whole chain. It looks back over a bounded window only, and says "unknown" beyond it, as it already does once the
/// undo records are pruned.
#[test]
fn balance_history_is_read_over_a_bounded_window_only() {
    use swanomaly_primitives::address::protocol_accounts::DEV_FUND;
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(37);
    let mut chain = open(dir.path(), Some(&g));
    chain.set_balance_window(3);
    let pool = swanomaly_state::exec::protocol(DEV_FUND);
    for i in 1..=6u64 {
        let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        chain.submit(b, CLOCK).unwrap();
    }
    assert_eq!(chain.balance_after(&pool, 0).unwrap(), None, "six blocks back is outside a window of three");
    assert_eq!(chain.balance_after(&pool, 2).unwrap(), None, "four back too");
    assert!(chain.balance_after(&pool, 3).unwrap().is_some(), "three back is inside");
    assert!(chain.balance_after(&pool, 6).unwrap().is_some());
}

#[test]
fn balances_after_past_heights_come_from_undo_records() {
    use swanomaly_primitives::address::protocol_accounts::DEV_FUND;
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(37);
    let mut chain = open(dir.path(), Some(&g));
    let pool = swanomaly_state::exec::protocol(DEV_FUND);
    let mut seen = vec![chain.balance_after(&pool, 0).unwrap().unwrap()];
    for i in 1..=5u64 {
        let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        chain.submit(b, CLOCK).unwrap();
        seen.push(swanomaly_state::Overlay::new(chain.store()).account(&pool).unwrap().balance);
    }
    // Every block credits the Development Fund account, and each past balance is recovered exactly.
    assert!(seen.windows(2).all(|w| w[1] > w[0]));
    for (h, expected) in seen.iter().enumerate() {
        assert_eq!(chain.balance_after(&pool, u64::try_from(h).unwrap()).unwrap(), Some(*expected));
    }
    assert_eq!(chain.balance_after(&pool, 6).unwrap(), None);
}

/// A node whose clock was wrong for a moment must not keep rejecting the true chain once the clock is right:
/// a branch refused only for being too far ahead of the local clock is not marked invalid.
#[test]
fn a_reorganisation_refused_for_the_clock_is_retried_after_the_clock_is_fixed() {
    let (keys, g) = devnet();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = open(d1.path(), Some(&g));
    let mut b = open(d2.path(), Some(&g));
    let mut rng = StdRng::seed_from_u64(7);
    for i in 1..=2u64 {
        let blk = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a.submit(blk.clone(), CLOCK).unwrap();
        b.submit(blk, CLOCK).unwrap();
    }
    let a3 = mine(&a, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 360, &mut rng);
    a.submit(a3, CLOCK).unwrap();
    let other_miner = Address::from_ed25519_public_key(&keys.founders[0].public_key());
    let b3 = mine(&b, &keys, other_miner, DEVNET_GENESIS_TIME + 365, &mut rng);
    b.submit(b3.clone(), CLOCK).unwrap();
    let b4 = mine(&b, &keys, other_miner, DEVNET_GENESIS_TIME + 485, &mut rng);
    b.submit(b4.clone(), CLOCK).unwrap();
    a.submit(b3, CLOCK).unwrap();
    let tip_before = a.tip_hash();
    // The local clock is more than MAX_FUTURE_DRIFT behind the branch.
    let wrong_clock = DEVNET_GENESIS_TIME - 10_000;
    assert!(a.submit(b4.clone(), wrong_clock).is_err());
    assert_eq!(a.tip_hash(), tip_before, "the original chain is restored");
    // Clock fixed: the branch was not marked invalid, so its next block brings the node onto the heavier branch.
    assert_eq!(a.submit(b4, CLOCK).unwrap(), Accepted::AlreadyKnown);
    let b5 = mine(&b, &keys, other_miner, DEVNET_GENESIS_TIME + 605, &mut rng);
    b.submit(b5.clone(), CLOCK).unwrap();
    assert!(matches!(a.submit(b5, CLOCK).unwrap(), Accepted::Reorganised { height: 5, .. }));
    assert_eq!(a.tip_hash(), b.tip_hash());
}

/// Measurement, not a check: restart time on a chain of `n` blocks, from the persisted state tree and with the
/// tree rebuilt from the stored values. Run with `--release -- --ignored --nocapture`.
#[test]
#[ignore = "measurement"]
fn restart_cost_measurement() {
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(11);
    for n in [1_000u64, 4_000, 16_000] {
        let dir = tempfile::tempdir().unwrap();
        let t = std::time::Instant::now();
        {
            let mut chain = open(dir.path(), Some(&g));
            for i in 1..=n {
                let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
                chain.submit(b, DEVNET_GENESIS_TIME + 120 * n + 1_000).unwrap();
            }
        }
        let build = t.elapsed();
        let mut from_tree = Vec::new();
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let chain = open(dir.path(), None);
            from_tree.push(t.elapsed().as_millis());
            assert_eq!(chain.height(), n);
        }
        ChainDb::open(dir.path()).unwrap().invalidate_tree().unwrap();
        let t = std::time::Instant::now();
        let chain = open(dir.path(), None);
        let rebuilt = t.elapsed().as_millis();
        assert_eq!(chain.height(), n);
        println!("RESTART n={n} build_s={:.1} reopen_ms={from_tree:?} rebuild_tree_ms={rebuilt}", build.as_secs_f64());
    }
}

fn transfer_from(k: &swanomaly_crypto::ed25519::KeyPair, nonce: u64, to: Address, amount: u64) -> SignedTransaction {
    let make = |fee: u64| {
        let tx = Transaction {
            chain_id: Network::Devnet.chain_id(),
            sender: k.address(),
            nonce,
            fee,
            kind: TxKind::Transfer { to, amount, memo: vec![] },
        };
        let id = tx.id().unwrap();
        SignedTransaction { tx, signatures: vec![KeySignature::ed25519(0, k.public_key(), k.sign(&id))] }
    };
    make(minimum_fee(encode(&make(0)).unwrap().len()))
}

fn mine_with(
    chain: &Chain,
    keys: &DevnetKeys,
    miner: Address,
    timestamp: u64,
    candidates: Vec<SignedTransaction>,
    rng: &mut StdRng,
) -> Block {
    let req = TemplateRequest { miner, timestamp, candidates, share_payouts: vec![] };
    let _ = rng;
    keys.mine(&chain.template(&req).unwrap(), vec![], chain.replay().as_ref()).unwrap()
}

/// Hardening item 10: after a reorganisation, the transactions of the disconnected blocks go back to the pool when
/// they can still execute; one that depended on funds created in a disconnected block is dropped, and a transaction
/// the new branch already includes is not pooled twice.
#[test]
fn reorganisation_returns_executable_transactions_to_the_pool() {
    use swanomaly_mempool::StoreView;
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(21);
    let x = swanomaly_crypto::ed25519::KeyPair::from_secret(&[41; 32]);
    let z = Address::from_ed25519_public_key(&[42; 32]);
    let t1 = faucet_transfer(&keys, x.address(), 100_000_000); // faucet nonce 0: funds X
    let t2 = transfer_from(&x, 0, z, 1_000); // X spends funds that only exist after t1
    let t_shared = faucet_transfer(&keys, z, 5_000); // another use of faucet nonce 0, on the heavier branch

    let (d_main, d_node, d_side) =
        (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // The branch our node will follow first: m1 carries t1, m2 carries t2.
    let mut main = open(d_main.path(), Some(&g));
    let m1 = mine_with(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120, vec![t1.clone()], &mut rng);
    main.submit(m1.clone(), CLOCK).unwrap();
    let m2 = mine_with(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 240, vec![t2.clone()], &mut rng);
    // The heavier branch from genesis: three blocks by another miner, the first one carries t_shared (faucet nonce 0).
    let other = Address::from_ed25519_public_key(&keys.founders[1].public_key());
    let mut side = open(d_side.path(), Some(&g));
    let s1 = mine_with(&side, &keys, other, DEVNET_GENESIS_TIME + 125, vec![t_shared.clone()], &mut rng);
    side.submit(s1.clone(), CLOCK).unwrap();
    let s2 = mine_with(&side, &keys, other, DEVNET_GENESIS_TIME + 245, vec![], &mut rng);
    side.submit(s2.clone(), CLOCK).unwrap();
    let s3 = mine_with(&side, &keys, other, DEVNET_GENESIS_TIME + 365, vec![], &mut rng);

    let mut node = crate::service::Node::open(d_node.path(), Some(&g)).unwrap();
    node.accept_block(m1, CLOCK).unwrap();
    node.accept_block(m2, CLOCK).unwrap();
    assert!(node.mempool.is_empty());
    node.accept_block(s1, CLOCK).unwrap();
    node.accept_block(s2, CLOCK).unwrap();
    assert!(matches!(node.accept_block(s3, CLOCK).unwrap(), Accepted::Reorganised { height: 3, .. }));

    let id = |t: &SignedTransaction| t.tx.id().unwrap();
    // t1 spends faucet nonce 0, which s1 already used for another transaction: t1 is stale on the new branch.
    assert!(!node.mempool.contains(&id(&t1)), "a transaction whose nonce the new branch used is not pooled");
    // t2 depended on t1's funds, which no longer exist: dropped, not left in the pool.
    assert!(!node.mempool.contains(&id(&t2)), "a transaction spending vanished funds is dropped");
    assert!(node.mempool.is_empty(), "nothing invalid stays in the pool");
    let view = StoreView { store: node.chain.store(), next_height: node.chain.height() + 1 };
    assert_eq!(node.mempool.select(&view, 2_000_000), Vec::<SignedTransaction>::new());
}

/// Hardening item 10, the plain case: a transaction only the old branch carried is back in the pool and a
/// template picks it up again.
#[test]
fn a_transaction_only_the_old_branch_carried_returns_to_the_pool() {
    use swanomaly_mempool::StoreView;
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(22);
    let to = Address::from_ed25519_public_key(&[43; 32]);
    let t1 = faucet_transfer(&keys, to, 7_000);
    let (d_main, d_node, d_side) =
        (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let main = open(d_main.path(), Some(&g));
    let m1 = mine_with(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120, vec![t1.clone()], &mut rng);
    let other = Address::from_ed25519_public_key(&keys.founders[1].public_key());
    let mut side = open(d_side.path(), Some(&g));
    let mut side_blocks = Vec::new();
    for i in 1..=2u64 {
        let b = mine_with(&side, &keys, other, DEVNET_GENESIS_TIME + 120 * i + 5, vec![], &mut rng);
        side.submit(b.clone(), CLOCK).unwrap();
        side_blocks.push(b);
    }
    let mut node = crate::service::Node::open(d_node.path(), Some(&g)).unwrap();
    node.accept_block(m1, CLOCK).unwrap();
    for b in side_blocks {
        node.accept_block(b, CLOCK).unwrap();
    }
    assert_eq!(node.chain.height(), 2);
    assert!(node.mempool.contains(&t1.tx.id().unwrap()), "the disconnected transaction is back in the pool");
    let view = StoreView { store: node.chain.store(), next_height: node.chain.height() + 1 };
    assert_eq!(node.mempool.select(&view, 2_000_000), vec![t1]);
}

/// Hardening item 10: a restart takes the most-work tip, not the last stored header.
#[test]
fn a_restart_takes_the_most_work_tip_not_the_last_stored_header() {
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(23);
    let (d_main, d_side) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut main = open(d_main.path(), Some(&g));
    let mut a_tip = None;
    for i in 1..=2u64 {
        let b = mine(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        a_tip = Some(b.header.hash().unwrap());
        main.submit(b, CLOCK).unwrap();
    }
    let other = Address::from_ed25519_public_key(&keys.founders[1].public_key());
    let side = open(d_side.path(), Some(&g));
    let s1 = mine(&side, &keys, other, DEVNET_GENESIS_TIME + 130, &mut rng);
    // The side block is the last header stored, with less work than the main chain.
    assert!(matches!(main.submit(s1, CLOCK).unwrap(), Accepted::SideChain { .. }));
    drop(main);
    let reopened = open(d_main.path(), None);
    assert_eq!(Some(reopened.tip_hash()), a_tip);
    assert_eq!(reopened.height(), 2);
}

/// A transaction that spends funds created by another transaction of a disconnected block is dropped even when the
/// funding transaction itself returns to the pool: the pool does not chain unconfirmed transactions, so the sender
/// has to send it again. Recorded as a limit, not a fault.
#[test]
fn a_dependent_transaction_is_dropped_while_its_funding_transaction_returns() {
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(24);
    let x = swanomaly_crypto::ed25519::KeyPair::from_secret(&[44; 32]);
    let z = Address::from_ed25519_public_key(&[45; 32]);
    let t1 = faucet_transfer(&keys, x.address(), 100_000_000);
    let t2 = transfer_from(&x, 0, z, 1_000);
    let (d_main, d_node, d_side) =
        (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut main = open(d_main.path(), Some(&g));
    let m1 = mine_with(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120, vec![t1.clone()], &mut rng);
    main.submit(m1.clone(), CLOCK).unwrap();
    let m2 = mine_with(&main, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 240, vec![t2.clone()], &mut rng);
    let other = Address::from_ed25519_public_key(&keys.founders[1].public_key());
    let mut side = open(d_side.path(), Some(&g));
    let mut side_blocks = Vec::new();
    for i in 1..=3u64 {
        let b = mine_with(&side, &keys, other, DEVNET_GENESIS_TIME + 120 * i + 5, vec![], &mut rng);
        side.submit(b.clone(), CLOCK).unwrap();
        side_blocks.push(b);
    }
    let mut node = crate::service::Node::open(d_node.path(), Some(&g)).unwrap();
    node.accept_block(m1, CLOCK).unwrap();
    node.accept_block(m2, CLOCK).unwrap();
    for b in side_blocks {
        node.accept_block(b, CLOCK).unwrap();
    }
    assert_eq!(node.chain.height(), 3);
    assert!(node.mempool.contains(&t1.tx.id().unwrap()), "the funding transaction is back");
    assert!(!node.mempool.contains(&t2.tx.id().unwrap()), "the dependent transaction is dropped");
    assert_eq!(node.mempool.len(), 1);
}

/// Hardening item 11: a zero-amount transfer is a valid transaction that pays its fee and creates nothing for the
/// recipient (no state entry, so no state growth from it); a transfer of one cygnet creates the recipient entry and
/// still costs the fee floor.
#[test]
fn zero_amount_transfers_pay_the_fee_and_create_no_recipient_entry() {
    use swanomaly_mempool::StoreView;
    let (keys, g) = devnet();
    let mut rng = StdRng::seed_from_u64(25);
    let run = |amount: u64, recipient: u8, rng: &mut StdRng| {
        let dir = tempfile::tempdir().unwrap();
        let mut node = crate::service::Node::open(dir.path(), Some(&g)).unwrap();
        let tx = faucet_transfer(&keys, Address::from_ed25519_public_key(&[recipient; 32]), amount);
        let fee = tx.tx.fee;
        {
            let crate::service::Node { chain, mempool, .. } = &mut node;
            let view = StoreView { store: chain.store(), next_height: chain.height() + 1 };
            mempool.insert(tx.clone(), &view).expect("a transfer at the fee floor is accepted into the pool");
        }
        let req = TemplateRequest {
            miner: keys.miner_address(),
            timestamp: DEVNET_GENESIS_TIME + 120,
            candidates: node.mempool.select(&StoreView { store: node.chain.store(), next_height: 1 }, 2_000_000),
            share_payouts: vec![],
        };
        assert_eq!(req.candidates.len(), 1);
        let _ = &rng;
        let block = keys.mine(&node.chain.template(&req).unwrap(), vec![], node.chain.replay().as_ref()).unwrap();
        assert_eq!(block.body.transactions.len(), 1, "the transaction is in the block");
        node.accept_block(block, CLOCK).unwrap();
        let faucet = Overlay::new(node.chain.store()).account(&keys.faucet.address()).unwrap();
        (node.chain.store().root(), fee, faucet.nonce)
    };
    let (root_zero_a, fee, nonce) = run(0, 61, &mut rng);
    let (root_zero_b, _, _) = run(0, 62, &mut rng);
    let (root_one_a, _, _) = run(1, 61, &mut rng);
    let (root_one_b, _, _) = run(1, 62, &mut rng);
    assert_eq!(nonce, 1, "the zero-amount transfer used the sender's nonce");
    assert_eq!(root_zero_a, root_zero_b, "a zero-amount transfer leaves no trace of the recipient in the state");
    assert_ne!(root_one_a, root_one_b, "a one-cygnet transfer creates the recipient entry");
    println!("DUST fee_floor_of_a_plain_transfer_cygnets={fee}");
}

#[test]
fn a_running_devnet_registers_only_the_tables_it_can_mine() {
    let keys = DevnetKeys::derive().unwrap();
    let config = keys.launch_genesis_config().unwrap();
    let codes: Vec<String> = config.tables.iter().map(|t| String::from_utf8_lossy(&t.code).into_owned()).collect();
    assert_eq!(codes.len(), crate::devnet::DEVNET_TABLES.len(), "{codes:?}");
    for code in crate::devnet::DEVNET_TABLES {
        assert!(codes.iter().any(|c| c == code), "{code} is missing from {codes:?}");
    }
    let g = genesis::build(&config).unwrap();
    let overlay = Overlay::new(&g.store);
    assert_eq!(overlay.draw_candidates().unwrap().len(), codes.len());
}

/// ADR 0135: the six tables of this build, ATM-11 included, carry the same base weight.
#[test]
fn every_launch_table_has_the_same_weight() {
    let keys = DevnetKeys::derive().unwrap();
    let config = keys.launch_genesis_config().unwrap();
    assert_eq!(config.tables.len(), 6);
    assert!(config.tables.iter().any(|t| t.code == *b"ATM-11"));
    assert!(
        config.tables.iter().all(|t| t.base_weight == genesis::LAUNCH_BASE_WEIGHT),
        "{:?}",
        config.tables.iter().map(|t| t.base_weight).collect::<Vec<_>>()
    );
    assert!(genesis::weights_are_equal(&config.tables));
    // Every table holds 1/6 of the draw, and ATM (three tables here) half.
    let shares = genesis::family_shares(&config.tables);
    let atm = shares.iter().find(|f| f.family.code() == "ATM").unwrap();
    assert_eq!((atm.weight, atm.bps), (300, 5_000));
    let swx = shares.iter().find(|f| f.family.code() == "SWX").unwrap();
    assert_eq!((swx.weight, swx.bps), (100, 1_666));
}

/// ADR 0147: the testnet-program list goes into a genesis file only when every address is a valid address of that network, once, with an
/// amount; the file keeps its other fields.
#[test]
fn testnet_program_allocations_are_loaded_into_a_genesis_file() {
    use crate::genesis_file::{AllocationFile, FounderKeys};
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let mut file = GenesisFile::launch_template(Network::Mainnet, &keys).unwrap();
    let before = file.tables.len();
    let a = Address::from_ed25519_public_key(&[7; 32]).encode(Network::Mainnet).unwrap();
    let b = Address::from_ed25519_public_key(&[8; 32]).encode(Network::Mainnet).unwrap();
    let entry = |address: &str, amount| AllocationFile { address: address.to_owned(), amount };
    assert_eq!(file.set_allocations(vec![entry(&a, 5), entry(&b, 6)]).unwrap(), 2);
    assert_eq!(file.allocations.len(), 2);
    assert_eq!(file.tables.len(), before);
    // Refused: a testnet address in a mainnet genesis, a repeated address, a zero amount, a damaged address. The list is left as it was.
    let testnet = Address::from_ed25519_public_key(&[9; 32]).encode(Network::Testnet).unwrap();
    for bad in
        [vec![entry(&testnet, 1)], vec![entry(&a, 1), entry(&a, 2)], vec![entry(&a, 0)], vec![entry("swnm1qqqq", 1)]]
    {
        assert!(file.set_allocations(bad).is_err());
        assert_eq!(file.allocations.len(), 2);
    }
}

/// ADR 0150 point 4: a registry ceiling never exceeds the end of the table's calibrated curve, or the difficulty can ask for a rarity
/// no engine can answer (the testnet stops of 2026-12-14 and 2026-12-15).
#[test]
fn a_registry_ceiling_never_exceeds_the_end_of_its_curve() {
    use crate::genesis_file::FounderKeys;
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let mut file = GenesisFile::launch_template(Network::Mainnet, &keys).unwrap();
    assert_eq!(file.curve_ceiling_problems(), Vec::<String>::new(), "the template starts within every curve");
    let mut with_end = 0;
    for t in &file.tables {
        if let Some(end) = crate::calibration::reference_curve_max(t.table_id, t.version) {
            with_end += 1;
            assert!(t.cal_max <= end, "{}: cal_max {} above the curve end {end}", t.code, t.cal_max);
        }
    }
    assert!(with_end > 0, "no table of the template has a compiled curve");
    // The clamp acted: the template asks for 40 bits, and the tables whose curve stops earlier are lowered to it.
    assert!(file.tables.iter().any(|t| t.cal_max < 40 * swanomaly_primitives::params::BIT_UNIT));
    // Raise one such ceiling: the check names that table, and only it.
    let idx = file
        .tables
        .iter()
        .position(|t| crate::calibration::reference_curve_max(t.table_id, t.version).is_some())
        .unwrap();
    let end = crate::calibration::reference_curve_max(file.tables[idx].table_id, file.tables[idx].version).unwrap();
    file.tables[idx].cal_max = end + 1;
    let problems = file.curve_ceiling_problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains(&file.tables[idx].code));
}

/// ADR 0135, ADR 0157 and ADR 0166: the launch template has the seven tables at one weight, the founder's policies, and is refused until the
/// ceremony, the packages and the calibrations are filled in.
#[test]
fn the_launch_template_is_refused_until_it_is_filled_in() {
    use crate::genesis_file::{FounderKeys, LAUNCH_TABLES, launch_template_todo};
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let file = GenesisFile::launch_template(Network::Mainnet, &keys).unwrap();
    assert_eq!(file.network, "mainnet");
    let codes: Vec<&str> = file.tables.iter().map(|t| t.code.as_str()).collect();
    assert_eq!(codes, LAUNCH_TABLES);
    assert!(file.tables.iter().all(|t| t.base_weight == genesis::LAUNCH_BASE_WEIGHT));
    assert!(file.dev_fund_policy.threshold == 2 && file.dev_fund_policy.keys.len() == 3);
    // The launch list is the six tables whose AI task beats its baseline on real public data (ADR 0157) and SWX-04, the host of the Kepler task (ADR 0166); every other table is out.
    for code in ["ATM-03", "ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"] {
        assert!(codes.contains(&code), "{code}");
    }
    for code in ["ATM-11", "OCE-01", "ENE-01", "CYB-01", "SPA-02", "MTH-02", "GEO-08"] {
        assert!(!codes.contains(&code), "{code}");
    }
    assert_eq!(codes.len(), 7);
    // Nothing a ceremony, a package or a calibration must give is there: the todo list is long and the check refuses it.
    let todo = launch_template_todo(&file);
    assert!(todo.iter().any(|l| l.contains("ATM-03")) && todo.iter().any(|l| l.contains("genesis time")));
    assert!(genesis::build(&file.to_config().unwrap()).is_err());
    // A template is for the testnet or the mainnet, and it needs three keys per policy.
    assert!(GenesisFile::launch_template(Network::Devnet, &keys).is_err());
    let two = FounderKeys { dev_fund: vec![key(1), key(2)], ..keys.clone() };
    assert!(GenesisFile::launch_template(Network::Mainnet, &two).is_err());
}

/// ADR 0134 and the PQC completion plan: the founder's two policies can hold hybrid Ed25519 + ML-DSA-65 keys from block 0. The
/// genesis file writes such a key as `hybrid:` and the hex of both halves; the file, the template and the genesis check accept it,
/// and the rebuilt genesis has the same hash. (A change of genesis content only: no consensus rule is involved.)
#[test]
fn the_genesis_file_carries_hybrid_founder_keys() {
    use crate::genesis_file::FounderKeys;
    use swanomaly_crypto::auth::HybridKeyPair;
    use swanomaly_primitives::transaction::{AuthKey, MultisigPolicy};
    let hybrids = |first: u8| -> Vec<AuthKey> {
        (first..first + 3).map(|n| HybridKeyPair::from_ed25519_seed(&[n; 32]).public_key()).collect()
    };
    let (keys, _) = devnet();
    let mut config = keys.genesis_config().unwrap();
    config.dev_fund_policy = MultisigPolicy { threshold: 2, keys: hybrids(0x41), required: vec![] };
    config.table_council_policy = MultisigPolicy { threshold: 2, keys: hybrids(0x51), required: vec![] };
    let built = genesis::build(&config).unwrap();

    // The file holds hybrid keys as text and gives the same genesis back.
    let file = GenesisFile::from_config(&config);
    assert!(file.dev_fund_policy.keys.iter().chain(&file.table_council_policy.keys).all(|k| k.starts_with("hybrid:")));
    let text = serde_json::to_string_pretty(&file).unwrap();
    let back: GenesisFile = serde_json::from_str(&text).unwrap();
    assert_eq!(back.to_config().unwrap().dev_fund_policy, config.dev_fund_policy);
    assert_eq!(genesis::build(&back.to_config().unwrap()).unwrap().hash, built.hash);

    // The launch template takes the same text, and refuses a hybrid key that is cut short or holds a bad Ed25519 half.
    let texts = |list: &[AuthKey]| -> Vec<String> {
        list.iter()
            .map(|k| match k {
                AuthKey::Hybrid { ed25519, ml_dsa_65 } => {
                    format!("hybrid:{}{}", hex::encode(ed25519), hex::encode(ml_dsa_65.as_slice()))
                }
                AuthKey::Ed25519(e) => hex::encode(e),
            })
            .collect()
    };
    let founder_keys = FounderKeys { dev_fund: texts(&hybrids(0x41)), table_council: texts(&hybrids(0x51)) };
    let template = GenesisFile::launch_template(Network::Testnet, &founder_keys).unwrap();
    assert!(template.dev_fund_policy.keys.iter().all(|k| k.len() == "hybrid:".len() + 2 * (32 + 1_952)));
    let mut cut = founder_keys.clone();
    let shorter = cut.dev_fund[0].len() - 2;
    cut.dev_fund[0].truncate(shorter);
    assert!(GenesisFile::launch_template(Network::Testnet, &cut).is_err());
    let mut bad_half = config.clone();
    bad_half.dev_fund_policy.keys[0] = AuthKey::Hybrid {
        ed25519: [0; 32],
        ml_dsa_65: Box::new([0; swanomaly_primitives::transaction::ML_DSA_65_PUBLIC_KEY_LEN]),
    };
    assert!(genesis::build(&bad_half).is_err(), "an Ed25519 half that is not a valid key is refused at genesis");
}

#[test]
fn the_launch_time_and_the_bitcoin_anchor_go_into_the_genesis_file() {
    use crate::genesis_file::{FounderKeys, launch_template_todo};
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let mut file = GenesisFile::launch_template(Network::Testnet, &keys).unwrap();
    assert!(launch_template_todo(&file).iter().any(|l| l.contains("genesis time")));
    assert!(launch_template_todo(&file).iter().any(|l| l.contains("Bitcoin")));
    let block = hex::encode([0xab_u8; 32]);
    file.set_launch(1_800_000_000, &block).unwrap();
    assert_eq!((file.timestamp, file.bitcoin_block_hash.as_str()), (1_800_000_000, block.as_str()));
    let todo = launch_template_todo(&file);
    assert!(!todo.iter().any(|l| l.contains("genesis time") || l.contains("Bitcoin")));
    // Refused: zero time, zero or malformed hash; a refused call leaves the file as it was.
    let before = serde_json::to_string(&file).unwrap();
    assert!(file.set_launch(0, &block).is_err());
    assert!(file.set_launch(1, &hex::encode([0_u8; 32])).is_err());
    assert!(file.set_launch(1, "zz").is_err());
    assert!(file.set_launch(1, &block[..62]).is_err());
    assert_eq!(serde_json::to_string(&file).unwrap(), before);
}

/// The starting difficulty is a launch choice: the mainnet template flags the default minimum, the setter keeps to the consensus range and a
/// refused call leaves the file as it was.
#[test]
fn the_initial_difficulty_is_a_launch_choice() {
    use crate::genesis_file::{FounderKeys, launch_template_todo};
    use swanomaly_primitives::params::BIT_UNIT;
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let mut main = GenesisFile::launch_template(Network::Mainnet, &keys).unwrap();
    // ADR 0160: the mainnet template starts at 17 bits and is not flagged; a file lowered to the minimum is.
    assert_eq!(main.initial_difficulty_bits, 17 * BIT_UNIT);
    assert!(!launch_template_todo(&main).iter().any(|l| l.contains("initial difficulty")));
    main.set_initial_difficulty(12).unwrap();
    assert!(launch_template_todo(&main).iter().any(|l| l.contains("initial difficulty")));
    main.set_initial_difficulty(17).unwrap();
    assert_eq!(main.initial_difficulty_bits, 17 * BIT_UNIT);
    let before = serde_json::to_string(&main).unwrap();
    assert!(main.set_initial_difficulty(11).is_err());
    assert!(main.set_initial_difficulty(161).is_err());
    assert_eq!(serde_json::to_string(&main).unwrap(), before);
    // The testnet template is not flagged: its difficulty has its own history.
    let test = GenesisFile::launch_template(Network::Testnet, &keys).unwrap();
    assert_eq!(test.initial_difficulty_bits, swanomaly_primitives::params::L_MIN);
    assert!(!launch_template_todo(&test).iter().any(|l| l.contains("initial difficulty")));
}

/// ADR 0142: the training genesis goes through the genesis file and back; a file written before it has no `training` key and builds a
/// chain without models; a model that does not fit its shape is refused.
#[test]
fn the_training_genesis_goes_through_the_genesis_file() {
    let keys = DevnetKeys::derive().unwrap();
    let config = keys.genesis_config().unwrap();
    assert_eq!(config.training.models.len(), 5, "the devnet trains the five AI tables with a simulator task");
    let file = GenesisFile::from_config(&config);
    let text = serde_json::to_string_pretty(&file).unwrap();
    let back: GenesisFile = serde_json::from_str(&text).unwrap();
    let rebuilt = genesis::build(&back.to_config().unwrap()).unwrap();
    assert_eq!(rebuilt.hash, genesis::build(&config).unwrap().hash);
    let overlay = Overlay::new(&rebuilt.store);
    assert_eq!(overlay.training_params().unwrap().map(|t| t.start_height), Some(0));
    assert_eq!(overlay.model_tables().unwrap().len(), 5);

    // No `training` key: no models, no switch, a different state.
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    value.as_object_mut().unwrap().remove("training");
    let legacy: GenesisFile = serde_json::from_value(value).unwrap();
    let plain = genesis::build(&legacy.to_config().unwrap()).unwrap();
    assert_eq!(Overlay::new(&plain.store).model_tables().unwrap().len(), 0, "no model without a training genesis");
    assert_ne!(plain.store.root(), rebuilt.store.root());

    // A model with the wrong number of weights is refused.
    let mut broken = back;
    broken.training.as_mut().unwrap().models[0].weights.push(1);
    assert!(broken.to_config().and_then(|c| genesis::build(&c).map_err(Into::into)).is_err());
}

/// The launch genesis (ADR 0135) trains the AI tables it registers and only those.
#[test]
fn the_launch_genesis_trains_the_ai_tables_it_registers() {
    let keys = DevnetKeys::derive().unwrap();
    let config = keys.launch_genesis_config().unwrap();
    let ids: Vec<u32> = config.tables.iter().map(|t| t.table_id).collect();
    assert_ne!(config.training.models.len(), 0);
    for m in &config.training.models {
        assert!(ids.contains(&m.table_id), "model {} on a table that is not registered", m.table_id);
    }
    assert!(genesis::build(&config).is_ok());
}

/// ADR 0142 through the chain: every block trains the model of its table and no other, and the models are part of the state.
#[test]
fn every_block_trains_the_model_of_its_table() {
    let (keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let mut chain = open(dir.path(), Some(&g));
    let mut rng = StdRng::seed_from_u64(5);
    let mut drawn = std::collections::BTreeMap::<u32, u64>::new();
    for i in 1..=12u64 {
        let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        *drawn.entry(b.header.table_id).or_default() += 1;
        chain.submit(b, CLOCK).unwrap();
    }
    let overlay = Overlay::new(chain.store());
    for id in overlay.model_tables().unwrap() {
        let model = overlay.model(id).unwrap().unwrap();
        assert_eq!(model.version, drawn.get(&id).copied().unwrap_or(0), "table {id}");
    }
    // A block built by a node whose trainer does something else is refused once its table has a model; before that the two agree.
    let (d2, d3) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut honest, mut skipping) = (open(d2.path(), Some(&g)), open(d3.path(), Some(&g)));
    skipping.set_trainer(std::sync::Arc::new(Silent));
    // The tables with a model are re-read at every block: a table gets its model the first time a block is drawn on it, so a block is
    // refused as soon as a table is drawn a second time (the draw is random, so the loop runs until that happens, up to a generous bound).
    let mut refused = false;
    for i in 1..=600u64 {
        let b = mine(&skipping, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        let with_model = Overlay::new(honest.store()).model_tables().unwrap();
        if with_model.contains(&b.header.table_id) {
            assert!(honest.submit(b, CLOCK).is_err(), "block {i}: a skipped training step must be refused");
            refused = true;
            break;
        }
        honest.submit(b.clone(), CLOCK).unwrap();
        skipping.submit(b, CLOCK).unwrap();
    }
    assert!(refused, "no block of the first 600 was on a table that already had a model");
}

/// A trainer that returns the weights it was given and scores nothing.
struct Silent;

impl swanomaly_state::train::ModelTrainer for Silent {
    fn train(
        &self,
        r: &swanomaly_state::train::TrainRequest<'_>,
    ) -> Result<swanomaly_state::train::Trained, swanomaly_state::train::TrainError> {
        Ok(swanomaly_state::train::Trained {
            weights: r.weights.to_vec(),
            heldout: swanomaly_state::train::HeldoutSums::default(),
        })
    }
}

/// ADR 0142: the held-out seeds of block `h` come from block `h - 720` of the chain the block extends: found on the best chain, and
/// on a side branch by walking its headers; below height 720 there is none.
#[test]
fn the_heldout_anchor_is_the_block_720_below_on_the_branch_of_the_parent() {
    let (keys, g) = devnet();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut chain, mut other) = (open(d1.path(), Some(&g)), open(d2.path(), Some(&g)));
    let mut rng = StdRng::seed_from_u64(6);
    let mut hashes = vec![g.hash];
    for i in 1..=721u64 {
        let b = mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120 * i, &mut rng);
        let Accepted::Extended { hash, .. } = chain.submit(b.clone(), CLOCK).unwrap() else {
            panic!("not extended at {i}")
        };
        hashes.push(hash);
        if i <= 719 {
            other.submit(b, CLOCK).unwrap();
        }
    }
    assert_eq!(chain.heldout_anchor(&hashes[718], 718), None, "block 719 has no block 720 below it");
    assert_eq!(chain.heldout_anchor(&hashes[719], 719), Some(hashes[0]), "block 720 is anchored on the genesis");
    assert_eq!(chain.heldout_anchor(&hashes[721], 721), Some(hashes[2]));

    // A side branch from block 719: the child of its first block (height 720) is anchored on block 1, found by walking the headers.
    let founder = Address::from_ed25519_public_key(&keys.founders[0].public_key());
    let side = mine(&other, &keys, founder, DEVNET_GENESIS_TIME + 120 * 720 + 7, &mut rng);
    let Accepted::SideChain { hash: side_hash } = chain.submit(side, CLOCK).unwrap() else { panic!("a side block") };
    assert_ne!(side_hash, hashes[720]);
    assert_eq!(chain.heldout_anchor(&side_hash, 720), Some(hashes[1]));
}

#[test]
fn schedule_time_puts_a_template_on_the_120_second_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let mut node = Node::open(dir.path(), Some(&g)).unwrap();
    let far_clock = DEVNET_GENESIS_TIME + 5_000_000;
    // By default a template takes the wall clock it is given.
    let wall = node.template_and_shares(keys.miner_address(), far_clock).unwrap().0;
    assert_eq!(wall.template.timestamp, far_clock);
    // On the schedule it follows the parent, whatever the clock says, and a mined block on it is accepted.
    node.schedule_time = true;
    let mut parent = DEVNET_GENESIS_TIME;
    for height in 1..=3u64 {
        let (assembled, shares) = node.template_and_shares(keys.miner_address(), far_clock).unwrap();
        assert_eq!(assembled.template.timestamp, parent + 120, "height {height}");
        let block = keys.mine(&assembled, shares, node.chain.replay().as_ref()).unwrap();
        node.accept_block(block, far_clock).unwrap();
        parent += 120;
    }
    assert_eq!(node.chain.height(), 3);
}

/// Review 2026-12-19, H4 (a): a template for a miner address the node has not served costs the node lock for a whole build (0.5 to 1.4 s on a
/// busy chain), and the address is free to choose, so a client could hold the lock for ever with a new address per call. Builds for new
/// addresses draw on a budget: a burst, then a slow refill. A template already built is still handed out again without cost.
#[test]
fn templates_for_new_miner_addresses_draw_on_a_budget() {
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let keys = Arc::new(keys);
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None).with_devnet(Arc::clone(&keys));
    let backend: &dyn Backend = &shared;
    let mut refused_at = None;
    for i in 0..60u8 {
        let miner = Address::from_ed25519_public_key(&[i + 1; 32]);
        match backend.template(miner) {
            Ok(_) => {}
            Err(e) => {
                assert_eq!(e.code, swanomaly_rpc::codes::RATE_LIMITED);
                refused_at = Some(i);
                break;
            }
        }
    }
    let refused_at = refused_at.expect("a stream of new addresses must be refused at some point");
    assert!((15..=25).contains(&refused_at), "the burst is twenty builds, refused at {refused_at}");
    // The first address still gets its cached template for nothing.
    assert!(backend.template(Address::from_ed25519_public_key(&[1; 32])).is_ok());
}

#[test]
fn a_template_is_built_once_per_miner_and_tip() {
    use std::sync::Arc;

    // Many miner streams ask for a template on every event; the node builds one per miner and tip and hands it out again
    // while the tip and the paid shares are the same, so a burst of streams does not keep the node lock for seconds.
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let keys = Arc::new(keys);
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None).with_devnet(Arc::clone(&keys));
    let backend: &dyn Backend = &shared;
    let miner = keys.miner_address();
    let first = backend.template(miner).unwrap();
    let second = backend.template(miner).unwrap();
    assert_eq!(first.template.hash().unwrap(), second.template.hash().unwrap());
    assert_eq!(shared.cached_templates(), 1);

    // A new tip: the cached template is not handed out again, and the entry of the old tip is replaced.
    let mut rng = StdRng::seed_from_u64(5);
    produce_block_at(&shared, &keys, &mut rng, DEVNET_GENESIS_TIME + 120).unwrap();
    let third = backend.template(miner).unwrap();
    assert_eq!(third.template.height, first.template.height + 1);
    assert_eq!(shared.cached_templates(), 1);
}

/// W7: a round whose pool is full answers `RoundFull` (label `round_full`), not `Stale`: the share belongs to the right round, the pool just
/// cannot hold more, and the share is forgotten so that it can be sent again to another node.
#[test]
fn a_full_round_pool_says_round_full_and_not_stale() {
    use crate::service::{Node, ShareStatus};
    use swanomaly_primitives::block::{ShareLeaf, Template};
    use swanomaly_primitives::hash::Hash;
    use swanomaly_state::transition::RoundParams;
    let (keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let mut node = Node::open(dir.path(), Some(&g)).unwrap();
    let height = node.chain.height() + 1;
    let prev_hash = node.chain.tip_hash();
    let round =
        RoundParams { height, prev_hash, table_id: 1_001, table_version: 1, difficulty_bits: 786_432, rarity_bits: 0 };
    let leaf = |n: u32| {
        let mut nonce = [0u8; 32];
        nonce[..4].copy_from_slice(&n.to_le_bytes());
        ShareLeaf {
            template: Template {
                version: 1,
                chain_id: node.chain.tip().chain_id,
                height,
                prev_hash,
                timestamp: DEVNET_GENESIS_TIME + 120,
                table_id: 1_001,
                table_version: 1,
                difficulty_bits: 786_432,
                rarity_bits: 0,
                flags: 0,
                tx_root: Hash::default(),
                share_root: Hash::default(),
                state_root: Hash::default(),
                miner: keys.miner_address(),
            },
            nonce,
            trace_digest: Hash::default(),
            ticket: Hash::default(),
        }
    };
    let leaves: Vec<ShareLeaf> = (0..1_026).map(leaf).collect();
    for l in &leaves[..1_024] {
        assert!(matches!(node.keep_share(&round, l.clone()), ShareStatus::Kept { .. }));
    }
    assert_eq!(node.keep_share(&round, leaves[1_024].clone()), ShareStatus::RoundFull);
    // Forgotten: the same share is still "full", not "already known", and a share already kept is still a duplicate.
    assert_eq!(node.keep_share(&round, leaves[1_024].clone()), ShareStatus::RoundFull);
    assert_eq!(node.keep_share(&round, leaves[0].clone()), ShareStatus::Duplicate);
}

/// Review 2026-12-19, G-1: `genesis check` must show the founder payout address, the one irreversible consensus parameter it did not print: a genesis
/// file with another valid address passed with a new valid hash and nothing on the screen said so.
#[test]
fn the_genesis_check_shows_the_founder_payout_address() {
    use crate::genesis_file::FounderKeys;
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let mut file = GenesisFile::launch_template(Network::Mainnet, &keys).unwrap();
    assert!(file.founder_payout_line().unwrap().contains("NOT SET"), "an unset address is said to be unset");
    let payout = Address::from_ed25519_public_key(&[20; 32]).encode(Network::Mainnet).unwrap();
    file.set_founder_payout(&payout).unwrap();
    let line = file.founder_payout_line().unwrap();
    assert!(line.contains(&payout), "the address itself is printed: {line}");
}

/// Review F6: the genesis tools refuse an allocation to the founder payout address, whichever of the two is set first.
#[test]
fn the_genesis_tools_keep_the_founder_payout_address_out_of_the_allocations() {
    use crate::genesis_file::{AllocationFile, FounderKeys};
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let mut file = GenesisFile::launch_template(Network::Mainnet, &keys).unwrap();
    let payout = Address::from_ed25519_public_key(&[20; 32]).encode(Network::Mainnet).unwrap();
    let other = Address::from_ed25519_public_key(&[21; 32]).encode(Network::Mainnet).unwrap();
    let entry = |address: &str, amount| AllocationFile { address: address.to_owned(), amount };
    file.set_founder_payout(&payout).unwrap();
    assert!(file.set_allocations(vec![entry(&other, 5), entry(&payout, 6)]).is_err());
    assert!(file.allocations.is_empty(), "the list is left as it was");
    assert_eq!(file.set_allocations(vec![entry(&other, 5)]).unwrap(), 1);
    // The other order: an address that already holds an allocation cannot become the payout address.
    assert!(file.set_founder_payout(&other).is_err());
    assert_eq!(file.founder_payout.as_deref(), Some(payout.as_str()));
}

/// Review 2026-12-19, L1: the peer count went up at each connect and down at each disconnect, so a disconnect of a peer that had not been counted
/// made it wrap round to a huge number (it only feeds the metrics).
#[tokio::test]
async fn the_peer_count_cannot_wrap_round() {
    use crate::service::{NetState, on_p2p};
    use std::sync::atomic::Ordering;
    use swanomaly_p2p::{Event, PeerId};
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    drop(keys);
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None);
    let (commands, _kept) = tokio::sync::mpsc::channel(64);
    let mut net = NetState::default();
    let peer = PeerId::random();
    on_p2p(&shared, &commands, &mut net, Event::Disconnected(peer)).await;
    assert_eq!(shared.peer_count().load(Ordering::Relaxed), 0, "a disconnect of a peer never counted");
    on_p2p(&shared, &commands, &mut net, Event::Connected(peer)).await;
    on_p2p(&shared, &commands, &mut net, Event::Connected(peer)).await;
    assert_eq!(shared.peer_count().load(Ordering::Relaxed), 1, "the same peer twice is one peer");
    on_p2p(&shared, &commands, &mut net, Event::Disconnected(peer)).await;
    assert_eq!(shared.peer_count().load(Ordering::Relaxed), 0);
}

/// Review 2026-12-19, L3: the p2p key file is private to its owner and is the same key at the next start.
#[test]
fn the_p2p_identity_file_is_private_and_stable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("p2p.key");
    let first = crate::service::load_identity(&path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let again = crate::service::load_identity(&path).unwrap();
    assert_eq!(first.public().to_peer_id(), again.public().to_peer_id());
    assert!(!dir.path().join("p2p.key.new").exists(), "no half-written file is left");
}

/// ADR 0167, option B: `genesis check` compares the registry's commitments with the curves of this build, on the testnet and the mainnet.
#[test]
fn a_genesis_whose_commitment_is_not_this_builds_curve_is_listed() {
    use crate::genesis_file::FounderKeys;
    let key = |n: u8| hex::encode([n; 32]);
    let keys = FounderKeys { dev_fund: vec![key(1), key(2), key(3)], table_council: vec![key(4), key(5), key(6)] };
    let mut file = GenesisFile::launch_template(Network::Mainnet, &keys).unwrap();
    // The template has zero commitments: every launch table is listed.
    assert_eq!(file.commitment_problems().len(), file.tables.len());
    // `genesis set-calibration` writes this build's commitments: nothing is left to list.
    for t in &mut file.tables {
        t.calibration_commitment = hex::encode(crate::calibration::reference_commitment(t.table_id, t.version).unwrap());
    }
    assert_eq!(file.commitment_problems(), Vec::<String>::new());
    // One commitment from another curve: only that table is named, with both hashes.
    let other = hex::encode([7u8; 32]);
    let own = file.tables[2].calibration_commitment.clone();
    file.tables[2].calibration_commitment = other.clone();
    let problems = file.commitment_problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains(&file.tables[2].code) && problems[0].contains(&other) && problems[0].contains(&own));
    // The devnet is exempt.
    file.network = "devnet".into();
    assert_eq!(file.commitment_problems(), Vec::<String>::new());
}

/// ADR 0167, option A: a node whose build does not match the registry refuses to run, and one whose registry changes under it stops connecting blocks
/// and does not ban anyone.
#[test]
fn a_node_whose_build_does_not_match_the_registry_stops_instead_of_splitting() {
    use crate::chain::ChainError;
    let (keys, g) = devnet();
    let dir = tempfile::tempdir().unwrap();
    let mut node = crate::service::Node::open(dir.path(), Some(&g)).unwrap();
    // The devnet genesis commits to devnet-grade curves, not to the compiled ones: with the guard on, the node refuses.
    let problems = crate::calibration::registry_problems(&Overlay::new(node.chain.store()).tables().unwrap());
    assert!(!problems.is_empty(), "the devnet registry should differ from the compiled curves");
    // The same registry with each commitment set to the build's own curve (and a table the build has no curve for retired) has nothing to report.
    let mut fixed = Overlay::new(node.chain.store()).tables().unwrap();
    for t in &mut fixed {
        match crate::calibration::reference_commitment(t.entry.table_id, t.entry.version) {
            Some(c) => t.entry.calibration_commitment = c,
            None => t.status = 3,
        }
    }
    assert_eq!(crate::calibration::registry_problems(&fixed), Vec::<String>::new());
    let err = node.guard_tables().unwrap_err();
    assert!(matches!(err, ChainError::BuildMismatch(_)), "{err}");
    assert!(node.table_halt().is_some());
    // Halted: a valid block is not connected, and the error is not one that bans the sender.
    let mut rng = StdRng::seed_from_u64(5);
    let probe = {
        let other = tempfile::tempdir().unwrap();
        let chain = open(other.path(), Some(&g));
        mine(&chain, &keys, keys.miner_address(), DEVNET_GENESIS_TIME + 120, &mut rng)
    };
    let e = node.accept_block(probe, CLOCK).unwrap_err();
    assert!(matches!(e, ChainError::BuildMismatch(_)));
    assert!(!crate::service::is_false_proof(&e), "a refusal for our own build is not held against the sender");
    assert_eq!(node.chain.height(), 0);
}

/// A sponsorship from the faucet (nonce 0) on devnet table 9001, with the fee raised by `extra_percent`.
fn faucet_sponsorship(keys: &DevnetKeys, weight: u64, extra_percent: u64) -> SignedTransaction {
    let k = &keys.faucet;
    let make = |fee: u64| {
        let tx = Transaction {
            chain_id: Network::Devnet.chain_id(),
            sender: k.address(),
            nonce: 0,
            fee,
            kind: TxKind::SponsorTable {
                table_id: 9001,
                amount: weight * 720 * swanomaly_primitives::params::SPONSOR_P0,
                duration_blocks: 720,
            },
        };
        let id = tx.id().unwrap();
        SignedTransaction { tx, signatures: vec![KeySignature::ed25519(0, k.public_key(), k.sign(&id))] }
    };
    make(minimum_fee(encode(&make(0)).unwrap().len()) * (100 + extra_percent) / 100)
}

/// ADR 0171 follow-up: a sponsorship over the cap is refused by block assembly and must not keep its nonce in the pool, so the sender can
/// send the same nonce again at the ordinary fee (before this, the answer was "replacement fee too low").
#[test]
fn a_transaction_refused_by_a_consensus_rule_is_dropped_from_the_pool() {
    use swanomaly_mempool::StoreView;
    let dir = tempfile::tempdir().unwrap();
    let (keys, g) = devnet();
    let mut node = Node::open(dir.path(), Some(&g)).unwrap();
    let over_cap = faucet_sponsorship(&keys, 2_000, 0);
    let ok = faucet_sponsorship(&keys, 20, 0);
    {
        let Node { chain, mempool, .. } = &mut node;
        let view = StoreView { store: chain.store(), next_height: chain.height() + 1 };
        mempool.insert(over_cap.clone(), &view).expect("the pool does not check the sponsorship cap");
        assert!(mempool.insert(ok.clone(), &view).is_err(), "same nonce, same fee: not a replacement yet");
    }
    let assembled = node.template(keys.miner_address(), DEVNET_GENESIS_TIME + 120).unwrap();
    assert!(assembled.executed.transactions.is_empty(), "the sponsorship over the cap is left out of the block");
    assert_eq!(assembled.executed.rejected.len(), 1);
    assert_eq!(node.drop_refused(&assembled), 1);
    assert!(node.mempool.is_empty());
    {
        let Node { chain, mempool, .. } = &mut node;
        let view = StoreView { store: chain.store(), next_height: chain.height() + 1 };
        mempool.insert(ok.clone(), &view).expect("the same nonce is free again");
    }
    let assembled = node.template(keys.miner_address(), DEVNET_GENESIS_TIME + 120).unwrap();
    assert_eq!(assembled.executed.transactions.len(), 1, "the sponsorship within the cap is included");
    assert_eq!(node.drop_refused(&assembled), 0);
}
