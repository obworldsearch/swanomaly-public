//! The seven launch models trained by the chain itself on their real-data files, two held-out windows (an internal working paper).
//!
//! Ignored without the files: `SWANOMALY_REAL_DATA_DIR=<dir with the pinned <table id>.rds files> cargo test -p swanomaly-node --features devnet --test real_window -- --ignored --nocapture`.

#![cfg(feature = "devnet")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::print_stderr)]

use rand::SeedableRng;
use rand::rngs::StdRng;
use serde_json::json;
use swanomaly_node::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};
use swanomaly_node::service::{Node, Shared, produce_block_at};
use swanomaly_node::train::{RealChoice, use_real_data_with};
use swanomaly_rpc::{Backend, dispatch};
use swanomaly_state::genesis;

const SEVEN: [&str; 7] = ["ATM-03", "ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"];
const BLOCKS: u64 = 1_500;

#[test]
#[ignore = "needs the real files and several minutes: SWANOMALY_REAL_DATA_DIR=<dir> cargo test -p swanomaly-node --features devnet --test real_window -- --ignored --nocapture"]
fn the_chain_trains_the_seven_models_and_posts_the_first_window() {
    let dir = std::path::PathBuf::from(std::env::var("SWANOMALY_REAL_DATA_DIR").expect("SWANOMALY_REAL_DATA_DIR"));
    swanomaly_mined_train::real::install_dir(&dir).unwrap();
    let keys = DevnetKeys::derive().unwrap();
    let mut config = keys.genesis_config().unwrap();
    config.tables.retain(|t| SEVEN.contains(&String::from_utf8_lossy(&t.code).as_ref()));
    for t in &mut config.tables {
        t.base_weight = genesis::LAUNCH_BASE_WEIGHT;
    }
    let present: Vec<u32> = config.tables.iter().map(|t| t.table_id).collect();
    eprintln!("tables in the genesis: {present:?}");
    config.training.models.retain(|m| present.contains(&m.table_id));
    config.training.start_height = 0;
    let choices: Vec<RealChoice> = [(1003, 8), (1004, 8), (8006, 0), (9001, 0), (9004, 8), (15001, 4), (23012, 8)]
        .into_iter()
        .filter(|(id, _)| present.contains(id))
        .map(|(table_id, hidden)| RealChoice { table_id, hidden, k: 32, lr_q16: 32_768 })
        .collect();
    let moved = use_real_data_with(&mut config.training, &choices).unwrap();
    eprintln!("models on the real-data task: {moved:?}");
    let g = genesis::build(&config).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let shared = Shared::new(Node::open(tmp.path(), Some(&g)).unwrap(), None);
    let backend: &dyn Backend = &shared;
    let mut rng = StdRng::seed_from_u64(17);
    let started = std::time::Instant::now();
    for h in 1..=BLOCKS {
        produce_block_at(&shared, &keys, &mut rng, DEVNET_GENESIS_TIME + 120 * h).unwrap();
        if h % 250 == 0 {
            eprintln!("height {h} after {} s", started.elapsed().as_secs());
        }
    }
    let mut frozen_tables = 0;
    for id in &moved {
        let m = dispatch(backend, "get_model", &json!({ "table_id": id }), false).unwrap();
        eprintln!(
            "table {id}: steps (model version) {}, frozen window {}",
            m["version"],
            serde_json::to_string(&m["last_frozen_window"]).unwrap()
        );
        frozen_tables += usize::from(!m["last_frozen_window"].is_null());
    }
    assert_eq!(frozen_tables, moved.len(), "every model of the genesis closes its first window within {BLOCKS} blocks");
}
