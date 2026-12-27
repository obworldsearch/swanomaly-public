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
use swanomaly_pool::split::{ALL_BPS, Fee, Scheme};
use swanomaly_primitives::Address;
use swanomaly_primitives::block::ShareLeaf;
use swanomaly_primitives::params::BIT_UNIT;
use swanomaly_primitives::transaction::{
    AuthKey, AuthSig, MultisigPolicy, RegistryAction, SignedTransaction, Transaction, TxKind,
};
use swanomaly_state::BlockError;
use swanomaly_state::transition::check_block_cheap;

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

    // The chain: the pool's workers won block 5; block 6, of another miner, pays two of the pool's shares of its round; block 7 is won by
    // the pool again and lists one share of its own, worth 600: the pool has the builder's half and the miner's half of it.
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
            .insert(6, (block_of(other, 6, x6, vec![leaf(pool, 6, x6, 1), leaf(pool, 6, x6, 2)]), hash_of(0xa6, 6)));
        c.blocks.insert(7, (block_of(pool, 7, x7, vec![leaf(pool, 7, x7, 3)]), hash_of(0xa7, 7)));
        c.balances.insert(4, 1_000);
        c.balances.insert(5, 1_000 + 270);
        c.balances.insert(6, 1_270 + 800);
        c.balances.insert(7, 2_070 + w7 + 600);
        c.spendable = 10_000_000_000_000;
    }
    let mut book = ShareBook::default();
    add_shares(&mut book, (5, [5; 32]), &a, 3, &b, 1);
    add_shares(&mut book, (6, [6; 32]), &a, 3, &b, 1);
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
        scheme: Scheme::Proportional,
        start_height: Some(0),
        final_heights: Mutex::default(),
    };

    // 1. Booking: blocks 1..=9 (one block of lag below the tip 10).
    let report = settler.run_once().await.unwrap();
    assert_eq!((report.blocks, report.voided), (9, 0));
    assert_eq!(report.credited, 270 + 800 + w7 + 600);
    let books = ledger.books().unwrap();
    assert_eq!(books.cursor, Some(9));
    let kinds: Vec<(u64, Kind, u64)> = books.settled.iter().map(|s| (s.height, s.kind, s.amount)).collect();
    assert_eq!(
        kinds,
        vec![(5, Kind::Winner, 270), (6, Kind::Shares, 800), (7, Kind::Winner, w7 + 300), (7, Kind::Shares, 300)]
    );
    // Block 5: 10 % fee = 27, net 243 split 3:1 = 182 and 60, remainder 1.
    let s5 = &books.settled[0];
    assert_eq!((s5.fee, s5.remainder), (27, 1));
    assert_eq!((s5.parts[0].worker.as_str(), s5.parts[0].amount, s5.parts[1].amount), (a.as_str(), 182, 60));
    // Block 6 pays shares of its own round (3:1): net 720 -> 540 and 180.
    let s6 = &books.settled[1];
    assert_eq!((s6.round, s6.fee, s6.remainder, s6.parts[0].amount, s6.parts[1].amount), (6, 80, 0, 540, 180));
    // Block 7: both parts use round 7 (2:2).
    assert_eq!((books.settled[2].round, books.settled[3].round), (7, 7));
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
        scheme: Scheme::Proportional,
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
    assert!(
        ledger.books().unwrap().settled.iter().all(|s| s.hash != hex::encode(hash_of(0xa5, 5))),
        "the credit of the removed block is gone"
    );
    // A credit still on the chain is looked at once after maturity and then left alone by that process.
    let third = new_settler(&ledger, ShareBook::default());
    let r = third.run_once().await.unwrap();
    assert_eq!(r.voided, 0);
}

/// Solo: the block reward to the worker the pool recorded as its finder, the pay of each paid share to the worker who sent it, found again
/// from the block itself; and the same after a restart, from the shares file.
#[tokio::test]
async fn solo_books_a_block_to_its_finder_and_paid_shares_to_their_senders() {
    let [finder, first, second, loyal] = solo_block(Scheme::Solo { finder_bps: ALL_BPS, loyalty_rounds: 0 }).await;
    // The block reward and the builder's half of the two listed shares, worth 800 each.
    let winner = expected_winner(NET, 6, 0) + 800;
    assert_eq!(finder, winner - winner / 50, "the finder has the block reward, less 2 %");
    assert_eq!((first, second), (392, 392), "each paid share pays its sender");
    assert_eq!(loyal, 0, "work of an earlier round earns nothing in a plain solo pool");
}

#[tokio::test(flavor = "multi_thread")]
async fn solo_loyalty_splits_the_rest_of_a_block_over_the_shares_of_the_last_rounds() {
    let [finder, first, second, loyal] = solo_block(Scheme::Solo { finder_bps: 9_000, loyalty_rounds: 3 }).await;
    let winner = expected_winner(NET, 6, 0) + 800;
    let net = winner - winner / 50;
    let ninety = net * 9 / 10;
    // Rounds 4 to 6 hold: three shares of "d" (round 4), one of "a", one of "b" and the winning one of "c" (round 6).
    let rest = net - ninety;
    assert_eq!(finder, ninety + rest / 6);
    assert_eq!(loyal, rest * 3 / 6, "a worker who stayed earns a part of a block found by another");
    assert_eq!((first, second), (392 + rest / 6, 392 + rest / 6));
}

/// Block 6 of the pool: found by "c", with two paid shares of its round sent by "a" and "b"; "d" worked in round 4 only. What
/// [c, a, b, d] are owed under `scheme`, with a 2 % fee.
async fn solo_block(scheme: Scheme) -> [u64; 4] {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let pool = PoolKey::from_secret([4; 32]).address();
    let (a, b, c_) = (text(&address(21)), text(&address(22)), text(&address(23)));
    let (x5, x6) = ([5u8; 32], [6u8; 32]);
    let winning = block_of(pool, 6, x6, vec![leaf(pool, 6, x6, 1), leaf(pool, 6, x6, 2)]);
    let expected = expected_winner(NET, 6, 0);
    {
        let mut c = chain.lock().unwrap();
        c.tip = 8;
        c.other_miner = Some(address(200));
        c.blocks.insert(5, (block_of(address(200), 5, x5, vec![]), hash_of(0xa5, 5)));
        c.blocks.insert(6, (winning.clone(), hash_of(0xa6, 6)));
        c.balances.insert(5, 1_000);
        c.balances.insert(6, 1_000 + expected + 1_600);
    }
    let key_of = |t: &swanomaly_primitives::block::Template, nonce: &[u8; 32]| {
        swanomaly_consensus::lottery::attempt_seed(&t.hash().unwrap(), nonce)
    };
    let ledger = Ledger::open(dir.path()).unwrap();
    let mut lines = Vec::new();
    let mut line = |round: (u64, [u8; 32]), worker: &str, key: [u8; 32], uncounted: bool| {
        lines.push(swanomaly_pool::ledger::ShareEntry {
            h: round.0,
            prev: hex::encode(round.1),
            worker: worker.to_string(),
            key: hex::encode(key),
            uncounted,
        });
    };
    for (share, worker) in winning.body.share_payouts.iter().zip([&a, &b]) {
        line((6, x6), worker, key_of(&share.template, &share.nonce), false);
    }
    line((6, x6), &c_, key_of(&winning.header.template(), &winning.header.nonce), false);
    let d = text(&address(24));
    for i in 0..3u8 {
        line((4, [4u8; 32]), &d, [0x40 + i; 32], false);
    }
    ledger.shares().unwrap().append(&lines, true).unwrap();

    let settler = Settler {
        upstream: upstream_of(url).await,
        ledger: ledger.clone(),
        shares: Arc::new(Mutex::new(ledger.load_shares(0).unwrap())),
        pool,
        network: NET,
        fee: Fee::new(200).unwrap(),
        scheme,
        start_height: Some(0),
        final_heights: Mutex::default(),
    };
    settler.run_once().await.unwrap();
    let books = ledger.books().unwrap();
    let all = books.balances(10_000);
    assert_eq!(books.retained().unattributed, 0);
    for s in &books.settled {
        assert_eq!(s.parts.iter().map(|p| p.amount).sum::<u64>() + s.fee + s.remainder, s.amount);
    }
    [c_, a, b, d].map(|w| all.get(&w).map_or(0, |x| x.earned))
}

/// Booking reads the whole block: every kind of transaction the chain has today in a block the pool won must be read, and must not
/// change what the block is worth to the pool. A transfer to the pool in the same block is not a reward.
#[tokio::test]
async fn a_block_with_every_kind_of_transaction_is_read_and_booked() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let pool = PoolKey::from_secret([4; 32]).address();
    let other = address(200);
    let policy = MultisigPolicy::ed25519(1, &[[1; 32]], vec![]);
    let kinds = [
        TxKind::Transfer { to: pool, amount: 50, memo: vec![] },
        TxKind::MultisigCreate { policy: policy.clone() },
        TxKind::MultisigUpdate { policy },
        TxKind::SponsorTable { table_id: 1011, amount: 1_000_000, duration_blocks: 720 },
        TxKind::RegistryUpdate { action: RegistryAction::Retire { table_id: 1011 } },
    ];
    let x5 = [5u8; 32];
    let mut block = block_of(pool, 5, x5, vec![]);
    block.body.transactions = kinds
        .into_iter()
        .enumerate()
        .map(|(nonce, kind)| SignedTransaction {
            tx: Transaction { chain_id: NET.chain_id(), sender: other, nonce: nonce as u64, fee: 7, kind },
            signatures: vec![],
        })
        .collect();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 8;
        c.other_miner = Some(other);
        c.blocks.insert(5, (block, hash_of(0xa5, 5)));
        c.balances.insert(4, 1_000);
        c.balances.insert(5, 1_000 + 270 + 50);
    }
    let mut book = ShareBook::default();
    let a = text(&address(21));
    add_shares(&mut book, (5, x5), &a, 2, &text(&address(22)), 0);
    let ledger = Ledger::open(dir.path()).unwrap();
    let settler = Settler {
        upstream: upstream_of(url).await,
        ledger: ledger.clone(),
        shares: Arc::new(Mutex::new(book)),
        pool,
        network: NET,
        fee: Fee::new(0).unwrap(),
        scheme: Scheme::Proportional,
        start_height: Some(0),
        final_heights: Mutex::default(),
    };
    settler.run_once().await.unwrap();
    let books = ledger.books().unwrap();
    assert_eq!(books.cursor, Some(7), "booking went past the block");
    assert_eq!(books.balances(10_000)[&a].earned, 270);
}

/// What a launch build cannot read cannot be on a launch chain: the node uses the same types, refuses any other header version
/// and cannot decode a transaction kind it does not have. A change of either is an upgrade, and the pool must be upgraded with the
/// node.
#[test]
fn a_launch_chain_holds_no_other_header_version_and_no_other_transaction_kind() {
    let mut block = block_of(address(9), 5, [5; 32], vec![]);
    let now = check_block_cheap(NET.chain_id(), &block);
    assert!(
        matches!(now, Err(BlockError::Header("difficulty_bits"))),
        "this version passes the version check: {now:?}"
    );
    let current = block.header.version;
    for other in [current - 1, current + 1] {
        block.header.version = other;
        assert!(matches!(check_block_cheap(NET.chain_id(), &block), Err(BlockError::Encoding)), "version {other}");
    }
    let kind = |tag: u8| borsh::from_slice::<TxKind>(&[tag, 4, 243, 3, 0, 0]);
    assert!(kind(4).is_ok(), "the last kind of today (a registry update)");
    assert!(kind(5).is_err());
}

/// The node's mempool takes no transaction more than 64 nonces above the account's: a run that signed one payment per worker was refused at the
/// 66th and ended in an error on every pool with more workers than that. A run pays 64 workers and leaves the others for the next one.
#[tokio::test]
async fn a_payout_to_more_workers_than_the_mempool_takes_is_split_over_several_runs() {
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
    }
    let workers: Vec<Address> = (100..170u8).map(address).collect();
    for (i, w) in workers.iter().enumerate() {
        book_one(&ledger, 5 + u64::try_from(i).unwrap(), &text(w), 1_000);
    }
    let dry = payout::run(&upstream, &ledger, &key, &pool_text, 1, true).await.unwrap();
    assert_eq!((dry.planned.len(), dry.deferred), (64, 6));
    let first = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((first.sent.len(), first.deferred), (64, 6));
    mine_sent(&chain, 2_001, 64);
    // Every worker earns again before the next run: the six left over go first, the others wait for their turn.
    for (i, w) in workers.iter().enumerate() {
        book_one(&ledger, 200 + u64::try_from(i).unwrap(), &text(w), 1_000);
    }
    let second = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((second.sent.len(), second.deferred, second.lost), (64, 6, 0));
    for (worker, amount) in &first.sent.iter().map(|(w, a, _)| (w.clone(), *a)).collect::<Vec<_>>() {
        assert_eq!(*amount, 1_000, "{worker}");
    }
    let new: Vec<&(String, u64, String)> =
        second.sent.iter().filter(|(w, ..)| first.sent.iter().all(|(f, ..)| f != w)).collect();
    assert_eq!(new.len(), 6, "the workers left over are paid in the next run");
    assert!(new.iter().all(|(_, amount, _)| *amount == 2_000));
    mine_sent(&chain, 2_002, 128);
    let third = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((third.sent.len(), third.deferred, third.lost), (6, 0, 0));
    let c = chain.lock().unwrap();
    for w in &workers {
        assert_eq!(paid_to(&c.sent, w).iter().sum::<u64>(), 2_000, "every worker got what it earned, once");
    }
}

/// A node keeps the balance history for a limited number of blocks (1,440). A pool that was down longer met a paying block it could not read,
/// said to start again with `--start-height`, and did not look at that option because its books had a cursor: it stayed there for good.
#[tokio::test]
async fn a_pool_that_was_down_too_long_starts_again_from_the_height_it_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let pool = PoolKey::from_secret([4; 32]).address();
    let other = address(200);
    {
        let mut c = chain.lock().unwrap();
        c.tip = 3_000;
        c.other_miner = Some(other);
        // The pool's workers won a block it was not there to book, and one since.
        c.blocks.insert(100, (block_of(pool, 100, [1; 32], vec![]), hash_of(0xa1, 100)));
        c.blocks.insert(2_900, (block_of(pool, 2_900, [2; 32], vec![]), hash_of(0xa2, 2_900)));
        c.balances.insert(100, 270);
        c.balances.insert(2_900, 540);
        c.history_from = 1_560;
    }
    let mut book = ShareBook::default();
    book.credit(&(2_900, hex::encode([2u8; 32])), &text(&address(21)));
    let ledger = Ledger::open(dir.path()).unwrap();
    ledger.money().unwrap().append(&[swanomaly_pool::ledger::Entry::Cursor { height: 50 }], true).unwrap();
    let mut settler = Settler {
        upstream: upstream_of(url).await,
        ledger: ledger.clone(),
        shares: Arc::new(Mutex::new(book)),
        pool,
        network: NET,
        fee: Fee::new(0).unwrap(),
        scheme: Scheme::Proportional,
        start_height: None,
        final_heights: Mutex::default(),
    };
    let stuck = settler.run_once().await.unwrap_err();
    assert!(format!("{stuck:#}").contains("--start-height"), "{stuck:#}");

    // What the message says to do: start it again past that height.
    settler.start_height = Some(1_600);
    let report = settler.run_once().await.unwrap();
    assert_eq!(report.credited, 270);
    assert_eq!(ledger.books().unwrap().cursor, Some(2_999));
    // Left in the service file, the option does nothing once the books are past it.
    let again = settler.run_once().await.unwrap();
    assert_eq!((again.blocks, again.credited), (0, 0));
}

// Pool review of 2026-12-26.

/// One matured credit of 1,000 to one worker, on an account that has spent nothing, at tip 2,000.
async fn one_credit() -> (tempfile::TempDir, Arc<Mutex<Chain>>, Upstream, Ledger, PoolKey, Address) {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.tip = 2_000;
        c.spendable = 10_000_000_000;
    }
    let worker = address(21);
    // Books the pool has started, as every real one is.
    let mut settler = settler_of(&upstream, &ledger, ShareBook::default());
    settler.start_height = None;
    settler.run_once().await.unwrap();
    book_one(&ledger, 5, &text(&worker), 1_000);
    (dir, chain, upstream, ledger, PoolKey::from_secret([4; 32]), worker)
}

/// The tip was read before the account: a block arriving in between moved the nonce, the payment was not looked for in it, was taken for lost
/// and was paid a second time.
#[tokio::test]
async fn a_payment_mined_while_the_payout_reads_the_node_is_not_paid_twice() {
    let (_dir, chain, upstream, ledger, key, worker) = one_credit().await;
    let pool_text = text(&key.address());
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    chain.lock().unwrap().arrives_at_account = Some((2_001, 1));
    let next = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((next.lost, next.sent.len()), (0, 0));
    assert_eq!(paid_to(&chain.lock().unwrap().sent, &worker), vec![1_000]);
}

/// A reorganisation can put a payment in a block no higher than the tip it was signed at.
#[tokio::test]
async fn a_payment_a_reorganisation_put_lower_than_its_signing_tip_is_not_paid_twice() {
    let (_dir, chain, upstream, ledger, key, worker) = one_credit().await;
    let pool_text = text(&key.address());
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    mine_sent(&chain, 1_999, 1);
    chain.lock().unwrap().tip = 2_002;
    let next = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((next.lost, next.sent.len()), (0, 0));
    assert_eq!(paid_to(&chain.lock().unwrap().sent, &worker), vec![1_000]);
}

/// Books restored from a backup, or a copy made before the last payout, do not know the payment: paying from them pays twice.
#[tokio::test]
async fn books_that_miss_a_payment_of_the_account_pay_nothing() {
    let (_dir, chain, upstream, ledger, key, worker) = one_credit().await;
    let pool_text = text(&key.address());
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    mine_sent(&chain, 2_001, 1);
    let other = tempfile::tempdir().unwrap();
    let restored = Ledger::open(other.path()).unwrap();
    // The backup: books the pool started, holding the credit and not the payment.
    settler_of(&upstream, &restored, ShareBook::default()).run_once().await.unwrap();
    book_one(&restored, 5, &text(&worker), 1_000);
    let e = payout::run(&upstream, &restored, &key, &pool_text, 1, false).await.unwrap_err();
    assert!(format!("{e:#}").contains("accept-nonce"), "{e:#}");
    assert_eq!(paid_to(&chain.lock().unwrap().sent, &worker), vec![1_000]);
}

/// A node that cannot be reached has not refused the payment, which may be in its mempool.
#[tokio::test]
async fn a_payment_is_not_voided_because_the_node_cannot_be_reached() {
    let (_dir, chain, upstream, ledger, key, _worker) = one_credit().await;
    let pool_text = text(&key.address());
    chain.lock().unwrap().send_down = true;
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap_err();
    let tx = ledger.books().unwrap().paid[0].tx.clone();
    assert!(payout::void(&upstream, &ledger, &pool_text, &tx).await.is_err());
    assert_eq!(ledger.books().unwrap().paid.len(), 1);
}

/// A line cut short by a crash was dropped on reading, but the next append was glued to it: the file could not be read again, and the entry
/// appended was gone with it.
#[test]
fn an_append_after_a_line_cut_short_by_a_crash_keeps_the_file_readable() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = Ledger::open(dir.path()).unwrap();
    std::fs::write(ledger.money_path(), "{\"t\":\"cursor\",\"height\":3}\n{\"t\":\"cursor\",\"hei").unwrap();
    book_one(&ledger, 5, "a", 7);
    let books = ledger.books().unwrap();
    assert_eq!((books.cursor, books.settled.len()), (Some(3), 1));
    // A whole line that only lacks its newline is kept.
    std::fs::write(ledger.money_path(), "{\"t\":\"cursor\",\"height\":3}").unwrap();
    book_one(&ledger, 5, "a", 7);
    let books = ledger.books().unwrap();
    assert_eq!((books.cursor, books.settled.len()), (Some(3), 1));
}

fn settler_of(upstream: &Upstream, ledger: &Ledger, book: ShareBook) -> Settler {
    Settler {
        upstream: upstream.clone(),
        ledger: ledger.clone(),
        shares: Arc::new(Mutex::new(book)),
        pool: PoolKey::from_secret([4; 32]).address(),
        network: NET,
        fee: Fee::new(0).unwrap(),
        scheme: Scheme::Proportional,
        start_height: Some(0),
        final_heights: Mutex::default(),
    }
}

/// Only booked blocks were compared with the chain. A reorganisation whose old branch paid the pool nothing went unseen, and a block the pool
/// won on the new branch, below the cursor, was never booked: its workers were never paid.
#[tokio::test]
async fn a_pool_block_that_a_reorganisation_brings_below_the_cursor_is_booked() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    let pool = PoolKey::from_secret([4; 32]).address();
    let a = text(&address(21));
    chain.lock().unwrap().tip = 5;
    let mut book = ShareBook::default();
    add_shares(&mut book, (5, [5; 32]), &a, 1, &a, 0);
    let settler = settler_of(&upstream, &ledger, book);
    settler.run_once().await.unwrap();
    chain.lock().unwrap().tip = 6;
    settler.run_once().await.unwrap();
    assert_eq!(ledger.books().unwrap().cursor, Some(5));
    // Blocks 4 and 5 are replaced; the new block 5 is the pool's.
    {
        let mut c = chain.lock().unwrap();
        c.blocks.insert(4, (block_of(address(200), 4, [4; 32], vec![]), hash_of(0xb4, 4)));
        c.blocks.insert(5, (block_of(pool, 5, [5; 32], vec![]), hash_of(0xb5, 5)));
        c.balances.insert(5, 270);
        c.tip = 7;
    }
    let report = settler.run_once().await.unwrap();
    assert_eq!(report.credited, 270);
    assert_eq!(ledger.books().unwrap().settled.len(), 1);
}

/// A node that is behind (restarted, or synchronised again) does not hold the blocks: that is no reorganisation.
#[tokio::test]
async fn a_node_that_is_behind_voids_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (url, chain, _work) = start().await;
    let upstream = upstream_of(url).await;
    let ledger = Ledger::open(dir.path()).unwrap();
    book_one(&ledger, 500, "a", 7);
    ledger.money().unwrap().append(&[swanomaly_pool::ledger::Entry::Cursor { height: 600 }], true).unwrap();
    chain.lock().unwrap().tip = 100;
    let mut settler = settler_of(&upstream, &ledger, ShareBook::default());
    settler.start_height = None;
    let report = settler.run_once().await.unwrap();
    assert_eq!(report.voided, 0);
    let books = ledger.books().unwrap();
    assert_eq!((books.settled.len(), books.cursor), (1, Some(600)));
}

/// A block holding one transfer of the pool that the books did not write.
fn mine_other(
    chain: &Arc<Mutex<Chain>>,
    height: u64,
    key: &PoolKey,
    to: Address,
    amount: u64,
    signing: payout::Signing,
) {
    let signed = payout::sign_transfer(key, key.address(), signing, NET, 0, to, amount).unwrap();
    let mut c = chain.lock().unwrap();
    let mut block = block_of(address(200), height, [0; 32], vec![]);
    block.body.transactions = vec![borsh::from_slice(&signed.raw).unwrap()];
    c.blocks.insert(height, (block, hash_of(0xc8, height)));
    c.tip = height;
    c.nonce = 1;
}

/// Another copy of the books paid under the same nonce and won: what these books wrote is lost, but paying on would pay the other worker a
/// second time.
#[tokio::test]
async fn a_payment_of_another_copy_of_the_books_stops_the_payout() {
    let (_dir, chain, upstream, ledger, key, worker) = one_credit().await;
    let pool_text = text(&key.address());
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    mine_other(&chain, 2_001, &key, address(22), 400, payout::Signing::Ed25519);
    let e = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap_err();
    assert!(format!("{e:#}").contains("another copy"), "{e:#}");
    assert_eq!(paid_to(&chain.lock().unwrap().sent, &worker), vec![1_000]);
}

/// The same payment under another signature (hybrid signatures differ each time) is that payment.
#[tokio::test]
async fn the_same_payment_under_another_signature_is_not_paid_again() {
    let (_dir, chain, upstream, ledger, key, worker) = one_credit().await;
    let pool_text = text(&key.address());
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    mine_other(&chain, 2_001, &key, worker, 1_000, payout::Signing::Hybrid);
    let next = payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap();
    assert_eq!((next.lost, next.sent.len()), (0, 0));
    assert_eq!(ledger.books().unwrap().confirmed.len(), 1);
}

/// A voided payment that another node still held, and mined, is noticed.
#[tokio::test]
async fn a_voided_payment_that_is_mined_after_all_is_not_paid_again() {
    let (_dir, chain, upstream, ledger, key, worker) = one_credit().await;
    let pool_text = text(&key.address());
    chain.lock().unwrap().refuse_send = Some("fee too low".into());
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap_err();
    let paid = ledger.books().unwrap().paid[0].clone();
    payout::void(&upstream, &ledger, &pool_text, &paid.tx).await.unwrap();
    {
        let mut c = chain.lock().unwrap();
        c.refuse_send = None;
        let mut block = block_of(address(200), 2_001, [0; 32], vec![]);
        block.body.transactions = vec![borsh::from_slice(&hex::decode(&paid.raw).unwrap()).unwrap()];
        c.blocks.insert(2_001, (block, hash_of(0xc9, 2_001)));
        c.tip = 2_001;
        c.nonce = 1;
    }
    assert!(payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.is_err());
    assert_eq!(paid_to(&chain.lock().unwrap().sent, &worker).len(), 0);
}

/// Interrupted while sending, then run again and again: one payment.
#[tokio::test]
async fn a_payout_interrupted_while_sending_and_repeated_pays_once() {
    let (_dir, chain, upstream, ledger, key, worker) = one_credit().await;
    let pool_text = text(&key.address());
    chain.lock().unwrap().send_down = true;
    payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap_err();
    chain.lock().unwrap().send_down = false;
    for _ in 0..3 {
        assert_eq!(payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap().sent.len(), 0);
    }
    mine_sent(&chain, 2_001, 1);
    for _ in 0..3 {
        assert_eq!(payout::run(&upstream, &ledger, &key, &pool_text, 1, false).await.unwrap().sent.len(), 0);
    }
    assert_eq!(paid_to(&chain.lock().unwrap().sent, &worker), vec![1_000]);
}
