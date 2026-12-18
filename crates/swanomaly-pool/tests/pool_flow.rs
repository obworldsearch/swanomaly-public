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
    let mut stream =
        node_a.subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone() }).await.unwrap().into_inner();
    let first = stream.message().await.unwrap().unwrap();
    assert_eq!(first.template_hash, t10.hash().unwrap());
    let sent: Template = borsh::from_slice(&first.template).unwrap();
    assert_eq!(sent.miner, pool_address, "the pool hands out its own address and nothing else");

    // A request for another address, and a call without a worker, are refused.
    let wrong = node_a.subscribe_work(pb::TemplateRequest { miner: a.clone() }).await.unwrap_err();
    assert_eq!(wrong.code(), Code::InvalidArgument);
    let (mut anonymous, mut anonymous_pool) = worker(&pool.url, None).await;
    let e = anonymous.subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone() }).await.unwrap_err();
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
    let e = node.get_template(pb::TemplateRequest { miner: pool.pool_text.clone() }).await.unwrap_err();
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
    let mut stream =
        node.subscribe_work(pb::TemplateRequest { miner: pool.pool_text.clone() }).await.unwrap().into_inner();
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
