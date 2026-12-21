//! Booking the pool address's credits from a node, and paying the workers: an in-process node with a chain written by hand.
#![allow(clippy::too_many_lines, missing_docs, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::{Arc, Mutex};

use common::*;
use swanomaly_crypto::auth::verify;
use swanomaly_pool::keyfile::PoolKey;
use swanomaly_pool::ledger::{Books, Kind, Ledger, ShareBook};
use swanomaly_pool::payout;
use swanomaly_pool::settle::{Settler, Upstream, expected_winner};
use swanomaly_pool::split::Fee;
use swanomaly_primitives::Address;
use swanomaly_primitives::block::ShareLeaf;
use swanomaly_primitives::params::BIT_UNIT;
use swanomaly_primitives::transaction::{AuthKey, AuthSig, MultisigPolicy, SignedTransaction, TxKind};

const L: i64 = 20 * BIT_UNIT;
const B: i64 = 6 * BIT_UNIT;

fn hash_of(tag: u8, height: u64) -> [u8; 32] {
    let mut h = [tag; 32];
    h[..8].copy_from_slice(&height.to_le_bytes());
    h
}

fn leaf(pool: swanomaly_primitives::Address, height: u64, prev: [u8; 32], n: u8) -> ShareLeaf {
    leaf_for(&template(pool, height, prev, L, B), [n; 32])
}

fn add_shares(book: &mut ShareBook, round: (u64, [u8; 32]), a: &str, na: u64, b: &str, nb: u64) {
    let key = (round.0, hex::encode(round.1));
    for i in 0..na {
        let mut k = [0u8; 32];
        k[0] = u8::try_from(i).unwrap();
        k[1] = 1;
        k[2] = u8::try_from(round.0).unwrap();
        book.reserve(&key, k);
        book.credit(&key, a);
    }
    for i in 0..nb {
        let mut k = [0u8; 32];
        k[0] = u8::try_from(i).unwrap();
        k[1] = 2;
        k[2] = u8::try_from(round.0).unwrap();
        book.reserve(&key, k);
        book.credit(&key, b);
    }
}

fn paid_to(sent: &[Vec<u8>], worker: &swanomaly_primitives::Address) -> Vec<u64> {
    // A payment sent again is the same transaction: count each once.
    let unique: std::collections::BTreeSet<&Vec<u8>> = sent.iter().collect();
    unique
        .into_iter()
        .filter_map(|raw| {
            let stx: SignedTransaction = borsh::from_slice(raw).ok()?;
            match &stx.tx.kind {
                TxKind::Transfer { to, amount, .. } if to == worker => Some(*amount),
                _ => None,
            }
        })
        .collect()
}

/// Puts every transaction the node was sent into a block at `height`, moves the tip there and sets the account nonce to `nonce`: the payments are
/// mined.
fn mine_sent(chain: &Arc<Mutex<Chain>>, height: u64, nonce: u64) {
    let mut c = chain.lock().unwrap();
    let unique: std::collections::BTreeSet<Vec<u8>> = c.sent.iter().cloned().collect();
    let txs: Vec<SignedTransaction> = unique.iter().map(|r| borsh::from_slice(r).unwrap()).collect();
    let mut block = block_of(address(200), height, [0; 32], vec![]);
    block.body.transactions = txs;
    c.blocks.insert(height, (block, hash_of(0xc6, height)));
    c.tip = height;
    c.nonce = nonce;
}

#[tokio::test]
async fn credits_are_booked_split_matured_voided_on_reorg_and_paid() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool = key.address();
    let pool_text = text(&pool);
    let (wa, wb) = (address(21), address(22));
    let (a, b) = (text(&wa), text(&wb));
    let other = address(200);

    // The chain: the pool's workers won block 5; block 6 pays two paid shares of round 5; block 7 is won by the pool again and pays one
    // paid share of round 6.
    let w7 = expected_winner(NET, 7, 0);
    {
        let mut c = chain.lock().unwrap();
        c.tip = 10;
        c.other_miner = Some(other);
        let x5 = [5u8; 32];
        let x6 = [6u8; 32];
        let x7 = [7u8; 32];
        c.blocks.insert(5, (block_of(pool, 5, x5, vec![]), hash_of(0xa5, 5)));
        c.blocks
            .insert(6, (block_of(other, 6, x6, vec![leaf(pool, 5, x5, 1), leaf(pool, 5, x5, 2)]), hash_of(0xa6, 6)));
        c.blocks.insert(7, (block_of(pool, 7, x7, vec![leaf(pool, 6, x6, 3)]), hash_of(0xa7, 7)));
        c.balances.insert(4, 1_000);
        c.balances.insert(5, 1_000 + 270);
        c.balances.insert(6, 1_270 + 800);
        c.balances.insert(7, 2_070 + w7 + 300);
        c.spendable = 10_000_000_000_000;
    }
    let mut book = ShareBook::default();
    add_shares(&mut book, (5, [5; 32]), &a, 3, &b, 1);
    add_shares(&mut book, (6, [6; 32]), &a, 1, &b, 1);
    add_shares(&mut book, (7, [7; 32]), &a, 2, &b, 2);
    let shares = Arc::new(Mutex::new(book));
    let channel = tonic::transport::Endpoint::from_shared(url.clone()).unwrap().connect().await.unwrap();
    let upstream = Upstream::new(channel);
    let ledger = Ledger::open(dir.path()).unwrap();
    let settler = Settler {
        upstream: upstream.clone(),
        ledger: ledger.clone(),
        shares: Arc::clone(&shares),
        pool,
        network: NET,
        fee: Fee::new(1_000).unwrap(),
        start_height: Some(0),
        final_heights: Mutex::default(),
    };

    // 1. Booking: blocks 1..=9 (one block of lag below the tip 10).
    let report = settler.run_once().await.unwrap();
    assert_eq!((report.blocks, report.voided), (9, 0));
    assert_eq!(report.credited, 270 + 800 + w7 + 300);
    let books = ledger.books().unwrap();
    assert_eq!(books.cursor, Some(9));
    let kinds: Vec<(u64, Kind, u64)> = books.settled.iter().map(|s| (s.height, s.kind, s.amount)).collect();
    assert_eq!(
        kinds,
        vec![(5, Kind::Winner, 270), (6, Kind::Shares, 800), (7, Kind::Winner, w7), (7, Kind::Shares, 300)]
    );
    // Block 5: 10 % fee = 27, net 243 split 3:1 = 182 and 60, remainder 1.
    let s5 = &books.settled[0];
    assert_eq!((s5.fee, s5.remainder), (27, 1));
    assert_eq!((s5.parts[0].worker.as_str(), s5.parts[0].amount, s5.parts[1].amount), (a.as_str(), 182, 60));
    // Block 6 pays the shares of round 5 (3:1), not of round 6: net 720 -> 540 and 180.
    let s6 = &books.settled[1];
    assert_eq!((s6.round, s6.fee, s6.remainder, s6.parts[0].amount, s6.parts[1].amount), (5, 80, 0, 540, 180));
    // Block 7: the winner part uses round 7 (2:2), the share part round 6 (1:1).
    assert_eq!((books.settled[2].round, books.settled[3].round), (7, 6));
    // Conservation: every cygnet booked is a part, a fee or a remainder.
    for s in &books.settled {
        assert_eq!(s.parts.iter().map(|p| p.amount).sum::<u64>() + s.fee + s.remainder, s.amount);
    }

    // 2. Nothing has matured at tip 10: a payout sends nothing.
    let nothing = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert!(nothing.sent.is_empty() && nothing.planned.is_empty());

    // 3. A reorganisation replaces block 7 before maturity: its credits are void and booked again from the new block.
    chain.lock().unwrap().blocks.get_mut(&7).unwrap().1 = hash_of(0xb7, 7);
    let report = settler.run_once().await.unwrap();
    assert_eq!(report.voided, 1);
    assert_eq!(report.blocks, 3, "blocks 7, 8 and 9 are read again");
    let books = ledger.books().unwrap();
    assert_eq!(books.settled.len(), 4);
    assert!(books.settled.iter().filter(|s| s.height == 7).all(|s| s.hash == hex::encode(hash_of(0xb7, 7))));

    // 4. At tip 725 only the credit of block 5 has matured (5 + 720): a dry run shows it and writes nothing; the real run pays it.
    chain.lock().unwrap().tip = 725;
    settler.run_once().await.unwrap();
    let dry = payout::run(&upstream, &ledger, &key, &pool_text, 1, true).await.unwrap();
    assert_eq!(dry.planned, vec![(a.clone(), 182), (b.clone(), 60)]);
    assert!(chain.lock().unwrap().sent.is_empty() && ledger.books().unwrap().paid.is_empty());
    let first = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!(first.sent.len(), 2);
    {
        let c = chain.lock().unwrap();
        assert_eq!(paid_to(&c.sent, &wa), vec![182]);
        assert_eq!(paid_to(&c.sent, &wb), vec![60]);
        for raw in &c.sent {
            let stx: SignedTransaction = borsh::from_slice(raw).unwrap();
            assert_eq!(stx.tx.sender, pool);
            let id = stx.tx.id().unwrap();
            verify(&stx.signatures[0].key, &id, &stx.signatures[0].signature).unwrap();
        }
    }

    // 5. The account's nonce has not moved: the payments are unconfirmed, so they are sent again and nothing new is made.
    let again = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((again.sent.len(), again.resent), (0, 2));
    assert_eq!(chain.lock().unwrap().sent.len(), 4);
    assert_eq!(ledger.books().unwrap().paid.len(), 2);
    mine_sent(&chain, 726, 2);

    // 6. At tip 800 every booked credit has matured. A worker under the minimum is not paid yet.
    chain.lock().unwrap().tip = 800;
    settler.run_once().await.unwrap();
    let books: Books = ledger.books().unwrap();
    let all = books.balances(800);
    let (ba, bb) = (all[&a], all[&b]);
    assert_eq!((ba.matured, bb.matured), (ba.earned, bb.earned));
    let big = payout::run(&upstream, &ledger, &key, &pool_text, ba.payable() + 1, false).await.unwrap();
    assert!(big.sent.is_empty(), "under the minimum nothing is paid");
    let rest = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!(rest.sent.len(), 2);
    {
        let c = chain.lock().unwrap();
        assert_eq!(paid_to(&c.sent, &wa).iter().sum::<u64>(), ba.earned, "A has been paid everything booked for A");
        assert_eq!(paid_to(&c.sent, &wb).iter().sum::<u64>(), bb.earned);
        // The pool never paid more than it was credited.
        let credited: u64 = books.settled.iter().map(|s| s.amount).sum();
        let paid: u64 = books.paid.iter().map(|p| p.amount).sum::<u64>() + ba.payable() + bb.payable();
        assert!(paid <= credited);
    }
    mine_sent(&chain, 801, 4);
    let done = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert!(done.sent.is_empty() && done.resent == 0, "everything is paid and confirmed");
}

#[tokio::test]
async fn a_payout_refuses_a_key_that_is_not_the_pool_account_and_never_exceeds_the_spendable_balance() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool_text = text(&key.address());
    let channel = tonic::transport::Endpoint::from_shared(url).unwrap().connect().await.unwrap();
    let upstream = Upstream::new(channel);
    let ledger = Ledger::open(dir.path()).unwrap();
    chain.lock().unwrap().tip = 2_000;
    // Another key than the pool's.
    let stranger = PoolKey::from_secret([5; 32]);
    let e = payout::run(&upstream, &ledger, &stranger, &pool_text, 1, false).await.unwrap_err();
    assert!(format!("{e:#}").contains("not the key of the pool address"));
    // A matured balance of 1,000 for a worker, but the account can spend only 500: nothing is sent.
    let journal = ledger.money().unwrap();
    let settled = swanomaly_pool::ledger::Settled {
        height: 5,
        hash: "x".into(),
        kind: Kind::Winner,
        round: 5,
        amount: 1_000,
        fee: 0,
        remainder: 0,
        parts: vec![swanomaly_pool::ledger::Part { worker: text(&address(21)), amount: 1_000 }],
    };
    journal.append(&[swanomaly_pool::ledger::Entry::Settled(settled)], true).unwrap();
    chain.lock().unwrap().spendable = 500;
    let r = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((r.sent.len(), r.unfunded), (0, 1));
    assert_eq!(chain.lock().unwrap().sent.len(), 0);
    // A second payout cannot run while the first holds the lock.
    let held = ledger.payout_lock().unwrap();
    let e = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap_err();
    assert!(format!("{e:#}").contains("another payout"));
    drop(held);
}

/// A matured credit of `amount` for `worker`, booked directly (at a tip far above its maturity).
fn book_one(ledger: &Ledger, height: u64, worker: &str, amount: u64) {
    let settled = swanomaly_pool::ledger::Settled {
        height,
        hash: format!("x{height}"),
        kind: Kind::Winner,
        round: height,
        amount,
        fee: 0,
        remainder: 0,
        parts: vec![swanomaly_pool::ledger::Part { worker: worker.to_string(), amount }],
    };
    ledger.money().unwrap().append(&[swanomaly_pool::ledger::Entry::Settled(settled)], true).unwrap();
}

async fn upstream_of(url: String) -> Upstream {
    Upstream::new(tonic::transport::Endpoint::from_shared(url).unwrap().connect().await.unwrap())
}

#[tokio::test]
async fn a_hybrid_pool_account_pays_a_hybrid_worker_with_the_hybrid_key_and_the_minimum_fee() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool = key.hybrid_address();
    assert_eq!(pool.0[0], 0x01);
    let pool_text = text(&pool);
    // The worker's payout address is a hybrid (version 0x01) address too.
    let worker = PoolKey::from_secret([6; 32]).hybrid_address();
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_000;
        c.spendable = 10_000_000_000;
        c.nonce = 3;
        // A hybrid account has no policy and needs none.
        c.multisig = false;
    }
    book_one(&ledger, 5, &text(&worker), 1_000_000);
    let report = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!(report.sent.len(), 1);
    let c = chain.lock().unwrap();
    assert_eq!(paid_to(&c.sent, &worker), vec![1_000_000]);
    let stx: SignedTransaction = borsh::from_slice(&c.sent[0]).unwrap();
    assert_eq!(stx.tx.sender, pool);
    assert_eq!(stx.tx.nonce, 3);
    let sig = &stx.signatures[0];
    assert!(matches!(sig.key, AuthKey::Hybrid { .. }) && matches!(sig.signature, AuthSig::Hybrid { .. }));
    assert_eq!(Address::from_auth_key(&sig.key), pool, "the key in the record is the pool address's key");
    verify(&sig.key, &stx.tx.id().unwrap(), &sig.signature).unwrap();
    // The fee is the consensus minimum for the signed size (about 5.4 KB).
    assert_eq!(stx.tx.fee, swanomaly_consensus::rules::minimum_fee(c.sent[0].len()));
    assert!((5_300..5_500).contains(&c.sent[0].len()));
}

#[tokio::test]
async fn a_classical_pool_account_still_signs_ed25519_and_a_converted_one_signs_hybrid() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool_text = text(&key.address());
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    let (w1, w2) = (address(21), address(22));
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_000;
        c.spendable = 10_000_000_000;
    }
    // No policy: the Ed25519 key signs, 178 bytes, as before.
    book_one(&ledger, 5, &text(&w1), 1_000_000);
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    {
        let c = chain.lock().unwrap();
        let stx: SignedTransaction = borsh::from_slice(&c.sent[0]).unwrap();
        assert_eq!(stx.tx.sender, key.address());
        assert!(matches!(stx.signatures[0].key, AuthKey::Ed25519(_)));
        assert_eq!(c.sent[0].len(), 178);
    }
    // The finished conversion in place (1-of-1 over the hybrid key): same address, hybrid signature.
    {
        let mut c = chain.lock().unwrap();
        c.nonce = 1;
        c.multisig = true;
        c.multisig_policy =
            borsh::to_vec(&MultisigPolicy { threshold: 1, keys: vec![key.hybrid().public_key()], required: vec![] })
                .unwrap();
    }
    book_one(&ledger, 6, &text(&w2), 2_000_000);
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    let c = chain.lock().unwrap();
    let last: SignedTransaction = borsh::from_slice(c.sent.last().unwrap()).unwrap();
    assert_eq!(last.tx.sender, key.address());
    assert!(matches!(last.signatures[0].key, AuthKey::Hybrid { .. }));
    verify(&last.signatures[0].key, &last.tx.id().unwrap(), &last.signatures[0].signature).unwrap();
}

#[tokio::test]
async fn an_account_in_the_two_of_two_step_is_not_paid_from() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool_text = text(&key.address());
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_000;
        c.spendable = 10_000_000_000;
        c.multisig = true;
        c.multisig_policy = borsh::to_vec(&MultisigPolicy {
            threshold: 2,
            keys: vec![AuthKey::Ed25519(key.ed25519().public_key()), key.hybrid().public_key()],
            required: vec![],
        })
        .unwrap();
    }
    book_one(&ledger, 5, &text(&address(21)), 1_000_000);
    for dry in [false, true] {
        let e = payout::run(&upstream, &ledger, &key, &pool_text, 1, dry).await.unwrap_err();
        assert!(format!("{e:#}").contains("half way through its conversion"), "{e:#}");
    }
    assert!(chain.lock().unwrap().sent.is_empty(), "nothing is sent, nothing is written");
    assert_eq!(ledger.books().unwrap().paid.len(), 0);
    // The hybrid address of the same key is a different account and is not affected by the policy of the classical one.
    assert_ne!(key.address(), key.hybrid_address());
}

#[tokio::test]
async fn a_key_that_is_not_the_pool_account_is_refused_for_both_addresses_of_another_key() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    let stranger = PoolKey::from_secret([5; 32]);
    for pool in [stranger.address(), stranger.hybrid_address()] {
        let e = payout::run(&upstream, &ledger, &key, &text(&pool), 1, false).await.unwrap_err();
        assert!(format!("{e:#}").contains("not the key of the pool address"), "{e:#}");
    }
}

/// Review 2026-12-19, P-6: "the nonce moved" was taken for "the payment is in a block". When another transaction took the nonce, the worker was
/// recorded as paid and never paid. The payment is looked for in the blocks; not found, it is lost and the worker is paid again.
#[tokio::test]
async fn a_payment_whose_nonce_another_transaction_took_is_paid_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool_text = text(&key.address());
    let worker = address(21);
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_000;
        c.spendable = 10_000_000_000;
        c.nonce = 0;
    }
    book_one(&ledger, 5, &text(&worker), 1_000);
    let first = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!(first.sent.len(), 1);
    // The account's nonce moves on, but the block that used it holds another transaction, not the payment.
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_001;
        c.nonce = 1;
    }
    let second = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!(second.lost, 1, "the payment never happened");
    assert_eq!(second.sent.len(), 1, "and the worker is paid again, with the next nonce");
    let books = ledger.books().unwrap();
    assert_eq!(books.paid.len(), 1);
    assert_eq!(books.paid[0].nonce, 1);
    assert!(books.confirmed.is_empty());
}

#[tokio::test]
async fn a_payment_found_in_a_block_is_confirmed_and_not_paid_twice() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool_text = text(&key.address());
    let worker = address(21);
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_000;
        c.spendable = 10_000_000_000;
    }
    book_one(&ledger, 5, &text(&worker), 1_000);
    assert_eq!(payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap().sent.len(), 1);
    mine_sent(&chain, 2_001, 1);
    let next = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((next.lost, next.sent.len()), (0, 0));
    let books = ledger.books().unwrap();
    assert_eq!((books.paid.len(), books.confirmed.len()), (1, 1));
}

/// P-6: a payment the node refuses for good blocked every later payment, and nothing could remove it.
#[tokio::test]
async fn a_payment_the_node_refuses_for_good_can_be_voided_and_is_then_paid_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool_text = text(&key.address());
    let worker = address(21);
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_000;
        c.spendable = 10_000_000_000;
        c.refuse_send = Some("fee too low".into());
    }
    book_one(&ledger, 5, &text(&worker), 1_000);
    let e = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap_err();
    assert!(format!("{e:#}").contains("void-payment"), "{e:#}");
    let tx = ledger.books().unwrap().paid[0].tx.clone();
    // Still blocked: the payment is on file and cannot be sent.
    assert_eq!(payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap().sent.len(), 0);
    // The node holding it already is not a reason to void it.
    chain.lock().unwrap().refuse_send = Some("already known".into());
    assert!(payout::void(&upstream, &ledger, &pool_text, &tx).await.is_err());
    assert_eq!(ledger.books().unwrap().paid.len(), 1);
    // A node that takes it makes it pending: not voided either.
    chain.lock().unwrap().refuse_send = None;
    assert!(payout::void(&upstream, &ledger, &pool_text, &tx).await.is_err());
    // Refused for good: voided, and the next payout pays the worker with the nonce that was held.
    chain.lock().unwrap().refuse_send = Some("fee too low".into());
    payout::void(&upstream, &ledger, &pool_text, &tx).await.unwrap();
    assert_eq!(ledger.books().unwrap().paid.len(), 0);
    chain.lock().unwrap().refuse_send = None;
    let again = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!(again.sent.len(), 1);
}

/// Review 2026-12-19, P-5: only the bookings younger than the maturity were checked against the chain. A pool that was down while a reorganisation
/// replaced a booked block, and came back after the maturity, kept the credit and paid workers from funds the chain never credited.
#[tokio::test]
async fn a_credit_whose_block_left_the_chain_while_the_pool_was_down_is_voided_after_maturity() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let key = PoolKey::from_secret([4; 32]);
    let pool = key.address();
    let a = text(&address(21));
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 10;
        c.blocks.insert(5, (block_of(pool, 5, [5; 32], vec![]), hash_of(0xa5, 5)));
        c.balances.insert(4, 1_000);
        c.balances.insert(5, 1_000 + 270);
        c.spendable = 10_000_000_000_000;
    }
    let mut book = ShareBook::default();
    add_shares(&mut book, (5, [5; 32]), &a, 1, &a, 0);
    let new_settler = |ledger: &Ledger, book: ShareBook| Settler {
        upstream: upstream.clone(),
        ledger: ledger.clone(),
        shares: Arc::new(Mutex::new(book)),
        pool,
        network: NET,
        fee: Fee::new(0).unwrap(),
        start_height: Some(0),
        final_heights: Mutex::default(),
    };
    let first = new_settler(&ledger, book);
    first.run_once().await.unwrap();
    assert_eq!(ledger.books().unwrap().settled.len(), 1);
    // The pool is down. A reorganisation replaces block 5, and the tip passes block 5 plus the maturity.
    {
        let mut c = chain.lock().unwrap();
        c.blocks.get_mut(&5).unwrap().1 = hash_of(0xb5, 5);
        c.tip = 5 + 720 + 50;
    }
    // A new process: the booking is checked although it is already mature, and found void.
    let second = new_settler(&ledger, ShareBook::default());
    let report = second.run_once().await.unwrap();
    assert_eq!(report.voided, 1);
    assert!(ledger.books().unwrap().settled.iter().all(|s| s.hash != hex::encode(hash_of(0xa5, 5))), "the credit of the removed block is gone");
    // A credit still on the chain is looked at once after maturity and then left alone by that process.
    let third = new_settler(&ledger, ShareBook::default());
    let r = third.run_once().await.unwrap();
    assert_eq!(r.voided, 0);
}
