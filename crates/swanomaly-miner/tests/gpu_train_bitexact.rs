//! The GPU training library against the CPU (ADR 0129): on thousands of seeds the card must give, bit for bit, the examples the CPU gives, and a whole
//! unit built from the card's examples must equal the unit built on the CPU (every leaf and the contribution). Needs a CUDA card and the library built
//! by `tools/build-train-gpu.sh`, so it only runs on request:
//!
//!   SWANOMALY_DEV_GPUS=1 tools/dev.sh env SWN_TRAIN_GPU_LIB=/work/crates/engine-cuda/out/swn_train_spa02.fatbin cargo test -p swanomaly-miner --release --test gpu_train_bitexact -- --ignored --nocapture

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::doc_markdown, clippy::cast_precision_loss)]

use std::path::PathBuf;
use std::time::Instant;

use engine_loader::train_gpu::GpuTrainer;
use swanomaly_mined_train::UnitSpec;
use swanomaly_mined_train::intnet::{Model, Shape};
use swanomaly_mined_train::wire::{AI_TABLES, example_for, seeds_for, work_for, work_from_examples};
use swanomaly_primitives::hash::tagged_hash_parts;

fn trainer() -> GpuTrainer {
    let path =
        PathBuf::from(std::env::var("SWN_TRAIN_GPU_LIB").expect("set SWN_TRAIN_GPU_LIB to swn_train_spa02.fatbin"));
    GpuTrainer::load(&path, 0).expect("the GPU library loads and CUDA device 0 exists")
}

#[test]
#[ignore = "needs a CUDA card and the library built by tools/build-train-gpu.sh"]
fn the_card_gives_the_cpu_examples_bit_for_bit() {
    let card = trainer();
    let seeds: Vec<[u8; 32]> =
        (0u32..4_096).map(|i| tagged_hash_parts("test/gpu-train", &[&i.to_le_bytes()])).collect();
    let started = Instant::now();
    let on_card = card.examples(&seeds).unwrap();
    let card_time = started.elapsed();
    let started = Instant::now();
    let on_cpu: Vec<(Vec<i32>, bool)> = seeds.iter().map(|s| example_for(AI_TABLES[0], s).unwrap()).collect();
    let cpu_time = started.elapsed();
    let positives = on_cpu.iter().filter(|(_, y)| *y).count();
    let mismatches = on_card.iter().zip(&on_cpu).filter(|(a, b)| a != b).count();
    println!(
        "{} seeds ({positives} positive): card {:.2} s ({:.0} runs/s), one CPU thread {:.2} s ({:.0} runs/s); mismatches {mismatches}",
        seeds.len(),
        card_time.as_secs_f64(),
        seeds.len() as f64 / card_time.as_secs_f64(),
        cpu_time.as_secs_f64(),
        seeds.len() as f64 / cpu_time.as_secs_f64(),
    );
    assert_eq!(mismatches, 0, "the card and the CPU disagree");
    assert!(positives > 0 && positives < seeds.len(), "the test set has both labels");
}

#[test]
#[ignore = "needs a CUDA card and the library built by tools/build-train-gpu.sh"]
fn a_unit_built_from_the_card_equals_the_cpu_unit() {
    let card = trainer();
    for (hidden, miner_byte) in [(0usize, 1u8), (8, 2)] {
        let model = Model::init(Shape { dim: 8, hidden }, &tagged_hash_parts("test/gpu-model", &[&[miner_byte]]));
        let spec = UnitSpec { table_id: AI_TABLES[0], model_version: 3, miner: [miner_byte; 32], unit_no: 9, runs: 32 };
        let from_cpu = work_for(&spec, &model).unwrap();
        let examples = card.examples(&seeds_for(&spec).unwrap()).unwrap();
        let from_card = work_from_examples(&spec, &model, &examples).unwrap();
        assert_eq!(from_card, from_cpu, "hidden {hidden}: leaves, contribution or hash differ");
    }
}
