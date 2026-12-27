//! The pool in front of an in-process node: templates, workers, pool shares, blocks.
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::*;
use miner_core::ticket_wins_pool_share;
use swanomaly_consensus::lottery::{ticket, ticket_wins_share};
use swanomaly_pool::ledger::{ShareEntry, read_entries};
use swanomaly_primitives::block::{ShareLeaf, Template};
use swanomaly_primitives::hash::encode;
use swanomaly_primitives::params::BIT_UNIT;
use swanomaly_rpc::grpc::pb;
use tonic::Code;

const L: i64 = 20 * BIT_UNIT;
const B: i64 = 6 * BIT_UNIT;
const BITS: u32 = 6;

#[derive(PartialEq, Debug, Clone, Copy)]
enum Class {
    Network,
    PoolOnly,
    Neither,
}

fn class_of(leaf: &ShareLeaf) -> Class {
    let t = &leaf.template;
    let tk = ticket(&leaf.trace_digest, &t.hash().unwrap());
    if ticket_wins_share(&tk, t.difficulty_bits, t.rarity_bits) {
        Class::Network
    } else if ticket_wins_pool_share(&tk, t.difficulty_bits, t.rarity_bits, BITS) {
        Class::PoolOnly
    } else {
        Class::Neither
    }
}

/// The `n`-th leaf of the wanted class on `t`.
fn find(t: &Template, want: Class, n: usize) -> ShareLeaf {
    let mut seen = 0;
    for i in 0..5_000_000u32 {
        let mut nonce = [0u8; 32];
        nonce[..4].copy_from_slice(&i.to_le_bytes());
        let leaf = leaf_for(t, nonce);
        if class_of(&leaf) == want {
            if seen == n {
                return leaf;
            }
            seen += 1;
        }
    }
    panic!("no leaf of class {want:?}");
}

fn raw(l: &ShareLeaf) -> pb::RawRequest {
    pb::RawRequest { raw: encode(l).unwrap() }
}

#[tokio::test]
async fn workers_get_pool_work_and_pool_shares_are_verified_and_counted_once() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, work) = start().await;
    let pool_address = address(9);
    let t10 = template(pool_address, 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t10)));
    let pool = start_pool(&url, pool_address, Arc::new(Stand), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let (a, b) = (text(&address(21)), text(&address(22)));

    // Work: the template of the pool, to a worker that says who it is.
    let (mut node_a, mut pool_a) = worker(&pool.url, Some(&a)).await;
    let mut stream = node_a
        .subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone(), ..Default::default() })
        .await
        .unwrap()
        .into_inner();
    let first = stream.message().await.unwrap().unwrap();
    assert_eq!(first.template_hash, t10.hash().unwrap());
    let sent: Template = borsh::from_slice(&first.template).unwrap();
    assert_eq!(sent.miner, pool_address, "the pool hands out its own address and nothing else");

    // A request for another address, and a call without a worker, are refused.
    let wrong =
        node_a.subscribe_work(pb::TemplateRequest { miner: a.clone(), ..Default::default() }).await.unwrap_err();
    assert_eq!(wrong.code(), Code::InvalidArgument);
    let (mut anonymous, mut anonymous_pool) = worker(&pool.url, None).await;
    let e = anonymous
        .subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone(), ..Default::default() })
        .await
        .unwrap_err();
    assert_eq!(e.code(), Code::Unauthenticated);
    let share = find(&t10, Class::PoolOnly, 0);
    assert_eq!(anonymous_pool.submit_pool_share(raw(&share)).await.unwrap_err().code(), Code::Unauthenticated);
    // The worker must not call itself the pool.
    let (_, mut as_pool) = worker(&pool.url, Some(&pool.pool_text)).await;
    assert_eq!(as_pool.submit_pool_share(raw(&share)).await.unwrap_err().code(), Code::InvalidArgument);

    // Terms.
    let terms = pool_a.get_pool_info(pb::Empty {}).await.unwrap().into_inner();
    assert_eq!((terms.pool_address.as_str(), terms.pool_share_bits, terms.fee_bps), (pool.pool_text.as_str(), BITS, 0));

    // A pool-only share counts, once.
    let r = pool_a.submit_pool_share(raw(&share)).await.unwrap().into_inner();
    assert_eq!(r.status, "pool_share");
    let again = pool_a.submit_pool_share(raw(&share)).await.unwrap().into_inner();
    assert_eq!(again.status, "already_known");
    assert!(chain.lock().unwrap().shares.is_empty(), "a pool-only share never reaches the node");

    // Another worker; a network share goes to the node as well.
    let (_, mut pool_b) = worker(&pool.url, Some(&b)).await;
    let r = pool_b.submit_pool_share(raw(&find(&t10, Class::PoolOnly, 1))).await.unwrap().into_inner();
    assert_eq!(r.status, "pool_share");
    let network = find(&t10, Class::Network, 0);
    let r = pool_a.submit_pool_share(raw(&network)).await.unwrap().into_inner();
    assert_eq!(r.status, "kept", "the node's own answer for a network share");
    assert_eq!(chain.lock().unwrap().shares, vec![encode(&network).unwrap()]);

    // Refused: a ticket above the pool threshold, a share that pays someone else, a bad encoding.
    let weak = find(&t10, Class::Neither, 0);
    assert_eq!(pool_a.submit_pool_share(raw(&weak)).await.unwrap_err().code(), Code::InvalidArgument);
    let mut other_miner = t10.clone();
    other_miner.miner = address(23);
    let hijack = leaf_for(&other_miner, [7; 32]);
    assert_eq!(pool_a.submit_pool_share(raw(&hijack)).await.unwrap_err().code(), Code::InvalidArgument);
    assert_eq!(
        pool_a.submit_pool_share(pb::RawRequest { raw: vec![1, 2, 3] }).await.unwrap_err().code(),
        Code::InvalidArgument
    );
    // A share of another round is stale, not an error.
    let old = template(pool_address, 9, [0; 32], L, B);
    let r = pool_a.submit_pool_share(raw(&find(&old, Class::PoolOnly, 0))).await.unwrap().into_inner();
    assert_eq!(r.status, "stale");

    // The books: round 10 has two shares of A and one of B, on disk too.
    let round = (10u64, hex::encode([1u8; 32]));
    let counts = pool.shares.lock().unwrap().counts(&round);
    assert_eq!((counts[&a], counts[&b]), (2, 1));
    let on_disk: Vec<ShareEntry> = read_entries(&pool.ledger.shares_path()).unwrap();
    assert_eq!(on_disk.len(), 3);
    assert!(on_disk.iter().all(|e| e.h == 10 && e.prev == round.1));

    // A new tip: workers get the new template at once and old shares are stale.
    let t11 = template(pool_address, 11, [2; 32], L, B);
    work.send_replace(Some(template_reply(&t11)));
    let next = stream.message().await.unwrap().unwrap();
    assert_eq!(next.height, 11);
    wait_round(&pool, 11).await;
    assert_eq!(
        pool_a.submit_pool_share(raw(&find(&t10, Class::PoolOnly, 2))).await.unwrap().into_inner().status,
        "stale"
    );

    // A block that pays the pool goes to the node; the finder gets a pool share for it. A block for someone else is refused.
    let mine = t11.clone().into_header([5; 32], [6; 32]);
    let block = swanomaly_primitives::block::Block {
        header: mine,
        body: swanomaly_primitives::block::BlockBody { transactions: vec![], share_payouts: vec![] },
    };
    let r = node_a.submit_block(pb::RawRequest { raw: encode(&block).unwrap() }).await.unwrap().into_inner();
    assert_eq!(r.status, "extended");
    assert_eq!(chain.lock().unwrap().submitted_blocks.len(), 1);
    let counts = pool.shares.lock().unwrap().counts(&(11, hex::encode([2u8; 32])));
    assert_eq!(counts[&a], 1);
    let mut elsewhere = block.clone();
    elsewhere.header.miner = address(23);
    let e = node_a.submit_block(pb::RawRequest { raw: encode(&elsewhere).unwrap() }).await.unwrap_err();
    assert_eq!(e.code(), Code::InvalidArgument);
    assert_eq!(chain.lock().unwrap().submitted_blocks.len(), 1);

    // Read-only calls the miner makes pass through; the rest of the node is not served.
    assert_eq!(node_a.get_network_info(pb::Empty {}).await.unwrap().into_inner().chain_id, NET.chain_id());
    assert_eq!(node_a.get_table_registry(pb::Empty {}).await.unwrap().into_inner().tables.len(), 0);
    let e = node_a.get_block(pb::BlockRequest { selector: None }).await.unwrap_err();
    assert_eq!(e.code(), Code::Unimplemented);
    let e = node_a.send_transaction(pb::RawRequest { raw: vec![] }).await.unwrap_err();
    assert_eq!(e.code(), Code::Unimplemented);
    assert_eq!(anonymous_pool.get_pool_info(pb::Empty {}).await.unwrap().into_inner().scheme, terms.scheme);
}

#[tokio::test]
async fn a_pool_does_not_hand_out_a_template_that_pays_someone_else() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let pool_address = address(9);
    // The node answers with a template for another address: the pool must not hand it out.
    work.send_replace(Some(template_reply(&template(address(30), 10, [1; 32], L, B))));
    let pool = start_pool(&url, pool_address, Arc::new(Stand), BITS, 0, 10_000, dir.path()).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(pool.state.current_round().is_none());
    let (mut node, _) = worker(&pool.url, Some(&text(&address(21)))).await;
    let e = node
        .get_template(pb::TemplateRequest { miner: pool.pool_text.clone(), ..Default::default() })
        .await
        .unwrap_err();
    assert_eq!(e.code(), Code::Unavailable);
}

#[tokio::test]
async fn a_client_that_floods_the_pool_is_rate_limited() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    work.send_replace(Some(template_reply(&template(address(9), 10, [1; 32], L, B))));
    let pool = start_pool(&url, address(9), Arc::new(Stand), BITS, 0, 1, dir.path()).await;
    wait_round(&pool, 10).await;
    let (_, mut p) = worker(&pool.url, Some(&text(&address(21)))).await;
    let mut limited = false;
    for _ in 0..60 {
        if let Err(e) = p.get_pool_info(pb::Empty {}).await {
            assert_eq!(e.code(), Code::ResourceExhausted);
            limited = true;
            break;
        }
    }
    assert!(limited, "a burst far above the rate must be refused");
}

#[tokio::test]
async fn a_hybrid_pool_address_and_hybrid_worker_addresses_are_accepted() {
    use swanomaly_pool::keyfile::PoolKey;
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    // The pool's own address is a hybrid (version 0x01) address, and so is the worker's payout address.
    let pool_address = PoolKey::from_secret([4; 32]).hybrid_address();
    let worker_address = PoolKey::from_secret([6; 32]).hybrid_address();
    assert_eq!((pool_address.0[0], worker_address.0[0]), (1, 1));
    let t10 = template(pool_address, 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t10)));
    let pool = start_pool(&url, pool_address, Arc::new(Stand), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let (mut node, mut pool_client) = worker(&pool.url, Some(&text(&worker_address))).await;
    let mut stream = node
        .subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone(), ..Default::default() })
        .await
        .unwrap()
        .into_inner();
    let first = stream.message().await.unwrap().unwrap();
    let sent: Template = borsh::from_slice(&first.template).unwrap();
    assert_eq!(sent.miner, pool_address);
    let share = find(&t10, Class::PoolOnly, 0);
    assert_eq!(pool_client.submit_pool_share(raw(&share)).await.unwrap().into_inner().status, "pool_share");
    // A hybrid worker still must not call itself the pool; a corrupted hybrid address is refused.
    let (_, mut as_pool) = worker(&pool.url, Some(&pool.pool_text)).await;
    assert_eq!(as_pool.submit_pool_share(raw(&share)).await.unwrap_err().code(), Code::InvalidArgument);
    let mut bad = text(&worker_address);
    let last = bad.pop().unwrap();
    bad.push(if last == 'q' { 'p' } else { 'q' });
    let (_, mut bad_pool) = worker(&pool.url, Some(&bad)).await;
    assert_eq!(bad_pool.submit_pool_share(raw(&share)).await.unwrap_err().code(), Code::InvalidArgument);
}

/// Review 2026-12-19, P-1: a block costs the node a check and goes to the node with no proof of work looked at by the pool, so a client that sends
/// junk blocks used the node's rate limit (shared by every call of the pool) for the price of one token each. A block costs many tokens now: an
/// honest miner finds one in hours, a flood of them is stopped after a few.
#[tokio::test]
async fn a_client_cannot_flood_the_node_through_the_pool_with_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, work) = start().await;
    let t = template(address(9), 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t)));
    let pool = start_pool(&url, address(9), Arc::new(Stand), BITS, 0, 10, dir.path()).await;
    wait_round(&pool, 10).await;
    let (mut node, _) = worker(&pool.url, Some(&text(&address(21)))).await;
    let block = swanomaly_primitives::block::Block {
        header: t.clone().into_header([5; 32], [6; 32]),
        body: swanomaly_primitives::block::BlockBody { transactions: vec![], share_payouts: vec![] },
    };
    let mut refused = 0;
    for _ in 0..8 {
        if let Err(e) = node.submit_block(pb::RawRequest { raw: encode(&block).unwrap() }).await {
            assert_eq!(e.code(), Code::ResourceExhausted);
            refused += 1;
        }
    }
    assert!(refused >= 5, "a burst of 8 blocks is mostly refused (refused {refused})");
    assert!(chain.lock().unwrap().submitted_blocks.len() <= 3, "and little of it reaches the node");
}

/// Review 2026-12-19, P-2: the pool took 1,000 work streams in all and none of them was tied to a client, so one address could open all of them
/// with workers that never read and the honest miners got "resource exhausted". A client has its own cap now.
#[tokio::test]
async fn one_client_cannot_take_all_the_work_streams_of_the_pool() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let t = template(address(9), 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t)));
    let pool = start_pool(&url, address(9), Arc::new(Stand), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let mut kept = Vec::new();
    let mut refused = 0;
    for i in 0..8u8 {
        let (mut node, _) = worker(&pool.url, Some(&text(&address(30 + i)))).await;
        match node.subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone(), ..Default::default() }).await {
            Ok(stream) => kept.push((node, stream)),
            Err(e) => {
                assert_eq!(e.code(), Code::ResourceExhausted);
                refused += 1;
            }
        }
    }
    assert_eq!(kept.len(), 4, "a client keeps the streams of its share ({} kept)", kept.len());
    assert_eq!(refused, 4);
}

/// Review 2026-12-19, P-3: when the shares file refused the line, the share's key stayed reserved: the worker's retry was answered "already known"
/// and the share was never credited. The key is released, so the retry is credited once the disk takes it again.
#[tokio::test]
async fn a_share_the_disk_refused_is_not_lost_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let pool_address = address(9);
    let t10 = template(pool_address, 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t10)));
    // The shares file exists but cannot be written to.
    let path = dir.path().join("shares.jsonl");
    std::fs::write(&path, "").unwrap();
    let journal = swanomaly_pool::ledger::Journal::unwritable(&path).unwrap();
    let pool = start_pool_with(&url, pool_address, Arc::new(Stand), BITS, 0, 10_000, dir.path(), journal).await;
    wait_round(&pool, 10).await;
    let (_, mut worker_pool) = worker(&pool.url, Some(&text(&address(21)))).await;
    let share = find(&t10, Class::PoolOnly, 0);
    let first = worker_pool.submit_pool_share(raw(&share)).await.unwrap_err();
    assert_eq!(first.code(), Code::Internal, "the pool says it cannot record the share");
    // Not `already_known`: the retry is looked at again (and refused again here, since the disk still refuses it).
    let retry = worker_pool.submit_pool_share(raw(&share)).await.unwrap_err();
    assert_eq!(retry.code(), Code::Internal, "the key was released: the retry reaches the journal again");
}

/// An engine that disagrees with every share: each one that passes the hash test is refused after its replay.
struct Liar;

impl swanomaly_state::replay::AttemptReplay for Liar {
    fn replay(
        &self,
        _: u32,
        _: u32,
        _: &[u8; 32],
        _: i64,
    ) -> Result<swanomaly_state::replay::Replayed, swanomaly_state::replay::ReplayError> {
        Ok(swanomaly_state::replay::Replayed { trace_digest: [0xee; 32], wins_block: false, wins_share: false })
    }
}

/// Review 2026-12-19, P-4: a client that keeps sending shares that pass the hash test and fail the replay used up the replay slots for nothing. After a
/// few refusals its shares are turned away before they cost a replay.
#[tokio::test]
async fn a_client_whose_shares_keep_failing_the_replay_is_turned_away() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let pool_address = address(9);
    let t10 = template(pool_address, 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t10)));
    let pool = start_pool(&url, pool_address, Arc::new(Liar), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let (_, mut w) = worker(&pool.url, Some(&text(&address(21)))).await;
    for n in 0..swanomaly_pool::gate::STRIKES_TO_BAN as usize {
        let e = w.submit_pool_share(raw(&find(&t10, Class::PoolOnly, n))).await.unwrap_err();
        assert_eq!(e.code(), Code::InvalidArgument, "refused after its replay, share {n}");
    }
    let e = w.submit_pool_share(raw(&find(&t10, Class::PoolOnly, 99))).await.unwrap_err();
    assert_eq!(e.code(), Code::ResourceExhausted, "the next one is turned away without a replay");
    assert!(e.message().contains("refused shares"), "{}", e.message());
}

/// An engine that takes its time.
struct Slow;

impl swanomaly_state::replay::AttemptReplay for Slow {
    fn replay(
        &self,
        a: u32,
        b: u32,
        seed: &[u8; 32],
        c: i64,
    ) -> Result<swanomaly_state::replay::Replayed, swanomaly_state::replay::ReplayError> {
        std::thread::sleep(std::time::Duration::from_millis(600));
        Stand.replay(a, b, seed, c)
    }
}

/// P-4: one client cannot hold every replay slot (the test pool has 4: a client holds 2).
#[tokio::test]
async fn one_client_does_not_take_every_replay_slot() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let pool_address = address(9);
    let t10 = template(pool_address, 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t10)));
    let pool = start_pool(&url, pool_address, Arc::new(Slow), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let (_, w) = worker(&pool.url, Some(&text(&address(21)))).await;
    let mut calls = Vec::new();
    for n in 0..4 {
        let mut w = w.clone();
        let share = raw(&find(&t10, Class::PoolOnly, n));
        calls.push(tokio::spawn(async move { w.submit_pool_share(share).await }));
    }
    let mut taken = 0;
    let mut turned = 0;
    for c in calls {
        match c.await.unwrap() {
            Ok(_) => taken += 1,
            Err(e) => {
                assert_eq!(e.code(), Code::ResourceExhausted, "{e}");
                turned += 1;
            }
        }
    }
    assert_eq!((taken, turned), (2, 2), "a client holds two of the four slots");
}

/// A block the node puts on a side chain counts no share, but who sent it stays on record (the solo scheme pays that worker if the block
/// ends up on the chain); a block the node refuses leaves no trace.
#[tokio::test]
async fn the_sender_of_a_block_is_recorded_even_when_the_node_keeps_it_aside() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, work) = start().await;
    let t = template(address(9), 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t)));
    chain.lock().unwrap().block_status = "side_chain".to_string();
    let pool = start_pool(&url, address(9), Arc::new(Stand), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let a = text(&address(21));
    let (mut node, _) = worker(&pool.url, Some(&a)).await;
    let block = swanomaly_primitives::block::Block {
        header: t.clone().into_header([5; 32], [6; 32]),
        body: swanomaly_primitives::block::BlockBody { transactions: vec![], share_payouts: vec![] },
    };
    node.submit_block(pb::RawRequest { raw: encode(&block).unwrap() }).await.unwrap();
    let key = swanomaly_consensus::lottery::attempt_seed(&t.hash().unwrap(), &[6; 32]);
    let round = (10, hex::encode([1u8; 32]));
    assert_eq!(pool.shares.lock().unwrap().owner(&round, &key).as_deref(), Some(a.as_str()));
    assert!(pool.shares.lock().unwrap().counts(&round).is_empty(), "no share for a block that is not on the chain");
    let on_disk: Vec<ShareEntry> = read_entries(&pool.ledger.shares_path()).unwrap();
    assert_eq!(on_disk.len(), 1);
    assert!(on_disk[0].uncounted && on_disk[0].worker == a);

    // Another worker sends the same block again once it is on the chain: the first sender stays, and the second gets nothing.
    chain.lock().unwrap().block_status = "extended".to_string();
    let (mut other, _) = worker(&pool.url, Some(&text(&address(22)))).await;
    other.submit_block(pb::RawRequest { raw: encode(&block).unwrap() }).await.unwrap();
    assert!(pool.shares.lock().unwrap().counts(&round).is_empty());
    assert_eq!(pool.shares.lock().unwrap().owner(&round, &key).as_deref(), Some(a.as_str()));
    // The first sender again: its share is counted now, once.
    node.submit_block(pb::RawRequest { raw: encode(&block).unwrap() }).await.unwrap();
    node.submit_block(pb::RawRequest { raw: encode(&block).unwrap() }).await.unwrap();
    assert_eq!(pool.shares.lock().unwrap().counts(&round)[&a], 1);
}

/// The node stops sending templates (it is catching up, or the link died): the pool used to go on handing out the last one for ever, and the
/// workers mined a round that was over. Their streams end with `UNAVAILABLE` now, and no share is taken until a template arrives.
#[tokio::test]
async fn work_the_node_no_longer_refreshes_is_dropped_and_the_workers_are_told() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let t = template(address(9), 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&t)));
    let journal = swanomaly_pool::ledger::Ledger::open(dir.path()).unwrap().shares().unwrap();
    let pool = start_pool_stale(&url, address(9), dir.path(), journal, std::time::Duration::from_secs(2)).await;
    wait_round(&pool, 10).await;
    let (mut node, mut pool_client) = worker(&pool.url, Some(&text(&address(21)))).await;
    let mut stream = node
        .subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone(), short_body: false })
        .await
        .unwrap()
        .into_inner();
    assert!(stream.message().await.unwrap().is_some());
    // From here the node is silent, also to a stream opened again (the fake node skips an empty value).
    work.send_replace(None);
    let end = tokio::time::timeout(std::time::Duration::from_secs(20), stream.message())
        .await
        .expect("the pool ends the stream when its work is stale")
        .unwrap_err();
    assert_eq!(end.code(), Code::Unavailable);
    let share = find(&t, Class::PoolOnly, 0);
    assert_eq!(pool_client.submit_pool_share(raw(&share)).await.unwrap_err().code(), Code::Unavailable);
}

/// The node allows one address 50 calls a second, and the pool is one address: its blocks, its shares and its booking share that budget. The
/// pool passed every worker's `GetNetworkInfo` and `GetTableRegistry` on to the node, so one client (allowed 100 calls a second by the pool)
/// could spend all of it. The pool answers them from a copy a few seconds old.
#[tokio::test]
async fn the_read_calls_of_the_workers_do_not_spend_the_rate_limit_of_the_pool_at_its_node() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, work) = start().await;
    work.send_replace(Some(template_reply(&template(address(9), 10, [1; 32], L, B))));
    let pool = start_pool(&url, address(9), Arc::new(Stand), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let (mut node, _) = worker(&pool.url, Some(&text(&address(21)))).await;
    for _ in 0..100 {
        assert_eq!(node.get_network_info(pb::Empty {}).await.unwrap().into_inner().chain_id, NET.chain_id());
        node.get_table_registry(pb::Empty {}).await.unwrap();
    }
    let c = chain.lock().unwrap();
    assert!(c.info_calls <= 3, "GetNetworkInfo reached the node {} times for 100 calls", c.info_calls);
    assert!(c.registry_calls <= 3, "GetTableRegistry reached the node {} times for 100 calls", c.registry_calls);
}

/// The break at an upgrade: the pool kept its own protocol version for every round, so from the upgrade height it refused every share of the
/// templates it handed out itself. The version and the flags of a share are those of the template the node serves.
#[tokio::test]
async fn the_pool_follows_the_protocol_version_of_the_nodes_template_across_an_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let pool_address = address(9);
    let below = template(pool_address, 10, [1; 32], L, B);
    work.send_replace(Some(template_reply(&below)));
    let pool = start_pool(&url, pool_address, Arc::new(Stand), BITS, 0, 10_000, dir.path()).await;
    wait_round(&pool, 10).await;
    let worker_address = text(&address(21));
    let (_, mut miner) = worker(&pool.url, Some(&worker_address)).await;
    let first = miner.submit_pool_share(raw(&find(&below, Class::PoolOnly, 0))).await.unwrap();
    assert_eq!(first.into_inner().status, "pool_share");

    // From the upgrade height the node's templates are version 2, with a header flag.
    let mut upgraded = template(pool_address, 11, [2; 32], L, B);
    upgraded.version = 2;
    upgraded.flags = 1;
    work.send_replace(Some(template_reply(&upgraded)));
    wait_round(&pool, 11).await;
    let share = find(&upgraded, Class::PoolOnly, 0);
    assert_eq!(miner.submit_pool_share(raw(&share)).await.unwrap().into_inner().status, "pool_share");
    // A late share of the round before the upgrade is stale, not a fault.
    let late = miner.submit_pool_share(raw(&find(&below, Class::PoolOnly, 1))).await.unwrap();
    assert_eq!(late.into_inner().status, "stale");
    // Another version or other flags than the served template's are refused in that round.
    let mut old_version = upgraded.clone();
    old_version.version = 1;
    let mut other_flags = upgraded.clone();
    other_flags.flags = 0;
    for wrong in [old_version, other_flags] {
        let e = miner.submit_pool_share(raw(&find(&wrong, Class::PoolOnly, 0))).await.unwrap_err();
        assert_eq!(e.code(), Code::InvalidArgument);
    }
}
