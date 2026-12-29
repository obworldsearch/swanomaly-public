//! The real miner (built-in ATM-11 engine) working for the pool, which replays its shares with the same reference simulator a node uses.
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use swanomaly_miner::{MinerStatus, Settings, mine};
use swanomaly_node::replay::ReferenceReplay;
use swanomaly_primitives::params::BIT_UNIT;

fn settings(endpoint: &str, payout: String, pool: Option<String>, cache: &std::path::Path) -> Settings {
    Settings {
        endpoint: endpoint.to_string(),
        payout,
        threads: 1,
        batch: 4,
        blocks: None,
        cache: cache.to_path_buf(),
        sources: vec![],
        local_packages: vec![],
        release_key: None,
        builtin: true,
        gpus: Vec::new(),
        gpu_only: false,
        simultaneous: false,
        pool,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pool_miner_mines_the_pool_template_and_the_pool_counts_its_pool_shares() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let pool_address = address(9);
    // ATM-11 at 8 bits of rarity: a share needs the 4-bit rarity (1 attempt in 16) and a ticket under an easy target; a block needs
    // 8 + 8 bits, about 1 attempt in 65,000, so the run is about shares.
    let t = template(pool_address, 1, [1; 32], 16 * BIT_UNIT, 8 * BIT_UNIT);
    work.send_replace(Some(template_reply(&t)));
    let pool = start_pool(&url, pool_address, Arc::new(ReferenceReplay), 6, 0, 10_000, dir.path()).await;
    wait_round(&pool, 1).await;

    let worker_address = text(&address(21));
    let status = Arc::new(Mutex::new(MinerStatus::default()));
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let miner = tokio::spawn(mine(
        settings(&pool.url, worker_address.clone(), Some(pool.pool_text.clone()), cache.path()),
        async move {
            let _ = stop_rx.await;
        },
        Arc::clone(&status),
    ));
    // Until the pool has counted a few shares (a generous bound; a share takes about 16 attempts).
    let mut counted = 0;
    for _ in 0..600 {
        counted = pool.state.counters.pool_shares.load(Ordering::Relaxed);
        if counted >= 3 && status.lock().unwrap().shares_verified >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = stop_tx.send(());
    miner.await.unwrap().unwrap();
    assert!(counted >= 3, "the pool counted {counted} shares");

    // Every share is counted for the worker's payout address, in the round of the template, and is on disk.
    let counts = pool.shares.lock().unwrap().counts(&(1, hex::encode([1u8; 32])));
    assert_eq!(counts.len(), 1);
    assert!(counts[&worker_address] >= 3);
    let on_disk: Vec<swanomaly_pool::ledger::ShareEntry> =
        swanomaly_pool::ledger::read_entries(&pool.ledger.shares_path()).unwrap();
    assert!(on_disk.len() >= 3 && on_disk.iter().all(|e| e.worker == worker_address));
    let st = status.lock().unwrap().clone();
    assert_eq!(st.pool.as_deref(), Some(pool.pool_text.as_str()));
    assert_eq!(st.payout.as_deref(), Some(worker_address.as_str()));
    assert!(st.shares_verified >= 1, "the miner saw the pool count its shares");
}

/// The rule of mainnet from block 300 on: every network share the official miner sends is taken and forwarded, whatever the pool's setting.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn in_the_open_lottery_no_network_share_of_the_official_miner_is_refused() {
    for bits in [0, 3, 6] {
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let (url, chain, work) = start().await;
        let pool_address = address(9);
        // 1 attempt in 32 is a network share, 1 in 2,048 a block. A block ends the round: the next template follows.
        let round = |height: u64| template(pool_address, height, [u8::try_from(height).unwrap(); 32], 11 * BIT_UNIT, 0);
        work.send_replace(Some(template_reply(&round(1))));
        let pool = start_pool(&url, pool_address, Arc::new(ReferenceReplay), bits, 0, 10_000, dir.path()).await;
        wait_round(&pool, 1).await;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let miner = tokio::spawn(mine(
            settings(&pool.url, text(&address(21)), Some(pool.pool_text.clone()), cache.path()),
            async move {
                let _ = stop_rx.await;
            },
            Arc::new(Mutex::new(MinerStatus::default())),
        ));
        let (mut forwarded, mut height) = (0, 1);
        for _ in 0..600 {
            let blocks = {
                let c = chain.lock().unwrap();
                forwarded = c.shares.len();
                c.submitted_blocks.len() as u64
            };
            if forwarded >= 5 {
                break;
            }
            if blocks >= height {
                height = blocks + 1;
                work.send_replace(Some(template_reply(&round(height))));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = stop_tx.send(());
        miner.await.unwrap().unwrap();
        let counted = pool.state.counters.pool_shares.load(Ordering::Relaxed);
        assert!(forwarded >= 5, "{bits} bits: {forwarded} network shares forwarded");
        assert!(counted >= forwarded as u64, "{bits} bits: {counted} counted, {forwarded} forwarded");
        assert_eq!(pool.state.counters.refused.load(Ordering::Relaxed), 0, "{bits} bits: a share was refused");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_solo_miner_pointed_at_a_pool_is_told_what_the_pool_pays() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let (url, _chain, work) = start().await;
    let pool_address = address(9);
    work.send_replace(Some(template_reply(&template(pool_address, 1, [1; 32], 16 * BIT_UNIT, 8 * BIT_UNIT))));
    let pool = start_pool(&url, pool_address, Arc::new(ReferenceReplay), 6, 0, 10_000, dir.path()).await;
    wait_round(&pool, 1).await;
    let status = Arc::new(Mutex::new(MinerStatus::default()));
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        mine(settings(&pool.url, text(&address(21)), None, cache.path()), std::future::pending(), status),
    )
    .await
    .expect("the pool refuses at once");
    let message = format!("{:#}", result.unwrap_err());
    // The solo miner sent no worker header, so the pool refuses before it hands out any work.
    assert!(message.contains("x-swanomaly-worker") || message.contains("this pool pays"), "{message}");
}
