//! Does training the AI slow down mining on the same card? Protocol fixed beforehand in
//! an internal working paper. Needs a CUDA card, the mining engine libraries built with `--features cuda` and the training
//! library built by `tools/build-train-gpu.sh`, so it only runs on request (see the analysis file for the exact command). It asserts nothing about speed:
//! it prints every block, and the result is read, not tuned.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::assertions_on_constants,
    clippy::assert_is_empty,
    clippy::print_stdout
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use engine_loader::train_gpu::GpuTrainer;
use swanomaly_mined_train::UnitSpec;
use swanomaly_mined_train::intnet::{Model, Shape};
use swanomaly_mined_train::wire::{AI_TABLES, seeds_for, work_from_examples};
use swanomaly_miner::benchmark_library;
use swanomaly_primitives::hash::tagged_hash_parts;
use swanomaly_tsf::Engine;

const BLOCK: Duration = Duration::from_secs(20);
const ROUNDS: usize = 4;
/// One unit every this long in condition R.
const REALISTIC_PERIOD: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Load {
    Alone,
    Worst,
    Realistic,
}

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("set {name}")))
}

/// One block of mining on the card, with the training load of `load` running next to it. Returns attempts per second and the units trained.
fn block(mine_lib: &std::path::Path, key: (u32, u32), card: &GpuTrainer, load: Load) -> (f64, u64) {
    let stop = AtomicBool::new(false);
    let units = AtomicU64::new(0);
    let model = Model::init(Shape { dim: 8, hidden: 8 }, &tagged_hash_parts("bench/model", &[&[1]]));
    let mut rate = 0.0;
    std::thread::scope(|s| {
        if load != Load::Alone {
            s.spawn(|| {
                let mut unit_no = 0u64;
                let mut next = Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    if load == Load::Realistic {
                        let now = Instant::now();
                        if now < next {
                            std::thread::sleep((next - now).min(Duration::from_millis(50)));
                            continue;
                        }
                        next = now + REALISTIC_PERIOD;
                    }
                    unit_no += 1;
                    let spec =
                        UnitSpec { table_id: AI_TABLES[0], model_version: 1, miner: [7; 32], unit_no, runs: 256 };
                    let examples = card.examples(&seeds_for(&spec).unwrap()).unwrap();
                    let work = work_from_examples(&spec, &model, &examples).unwrap();
                    assert!(!work.leaves.is_empty());
                    units.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        let (n, took) = benchmark_library(mine_lib, key, BLOCK, 1).unwrap();
        rate = n as f64 / took.as_secs_f64();
        stop.store(true, Ordering::Relaxed);
    });
    (rate, units.load(Ordering::Relaxed))
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn run_table(name: &str, lib_var: &str, key: (u32, u32), card: &GpuTrainer) {
    let lib = env_path(lib_var);
    println!("== {name}: warm-up block (discarded)");
    let _ = block(&lib, key, card, Load::Alone);
    let mut alone = Vec::new();
    let mut worst = Vec::new();
    let mut realistic = Vec::new();
    let mut worst_units = 0;
    let mut realistic_units = 0;
    for round in 0..ROUNDS {
        for load in [Load::Alone, Load::Worst, Load::Alone, Load::Realistic] {
            let (rate, units) = block(&lib, key, card, load);
            println!("{name} round {round} {load:?}: {rate:.0} attempts/s, {units} training units");
            match load {
                Load::Alone => alone.push(rate),
                Load::Worst => {
                    worst.push(rate);
                    worst_units += units;
                }
                Load::Realistic => {
                    realistic.push(rate);
                    realistic_units += units;
                }
            }
        }
    }
    let spread = |v: &[f64]| {
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(0.0, f64::max);
        (lo, hi)
    };
    let (a_lo, a_hi) = spread(&alone);
    let a = median(&mut alone.clone());
    let w = median(&mut worst.clone());
    let r = median(&mut realistic.clone());
    println!(
        "RESULT {name}: alone median {a:.0} (min {a_lo:.0}, max {a_hi:.0}, spread {:.1} %); worst case median {w:.0} = {:.3} of alone (blocks {:.3} to {:.3}), {worst_units} units in {} blocks; realistic median {r:.0} = {:.3} of alone (blocks {:.3} to {:.3}), {realistic_units} units",
        100.0 * (a_hi - a_lo) / a,
        w / a,
        spread(&worst).0 / a,
        spread(&worst).1 / a,
        worst.len(),
        r / a,
        spread(&realistic).0 / a,
        spread(&realistic).1 / a,
    );
}

#[test]
#[ignore = "needs a CUDA card, the CUDA engine libraries and the training library; runs about 12 minutes"]
fn mining_rate_with_and_without_training() {
    let card = GpuTrainer::load(&env_path("SWN_TRAIN_GPU_LIB"), 0).expect("the training library loads");
    run_table("SPA-02", "SWN_MINE_LIB_SPA02", (8002, 1), &card);
    run_table("FIN-01", "SWN_MINE_LIB_FIN01", (15001, 1), &card);
}

// ---- Follow-up: one unit at a time, resolved in time (an internal working paper) ----

const SLICE: Duration = Duration::from_secs(2);
const SLICES: usize = 100;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Full,
    CardOnly,
    CpuOnly,
}

fn one_unit(card: &GpuTrainer, model: &Model, kind: Kind, unit_no: u64, pre: &[(Vec<i32>, bool)]) -> f64 {
    let spec = UnitSpec { table_id: AI_TABLES[0], model_version: 1, miner: [7; 32], unit_no, runs: 256 };
    let started = Instant::now();
    match kind {
        Kind::Full => {
            let examples = card.examples(&seeds_for(&spec).unwrap()).unwrap();
            assert!(!work_from_examples(&spec, model, &examples).unwrap().leaves.is_empty());
        }
        Kind::CardOnly => {
            assert_eq!(card.examples(&seeds_for(&spec).unwrap()).unwrap().len(), 256);
        }
        Kind::CpuOnly => {
            let spec = UnitSpec { unit_no: 3, ..spec };
            assert!(!work_from_examples(&spec, model, pre).unwrap().leaves.is_empty());
        }
    }
    started.elapsed().as_secs_f64()
}

fn timeline(name: &str, lib_var: &str, key: (u32, u32), card: &std::sync::Arc<GpuTrainer>) {
    let lib = env_path(lib_var);
    let model =
        std::sync::Arc::new(Model::init(Shape { dim: 8, hidden: 8 }, &tagged_hash_parts("bench/model", &[&[1]])));
    // Examples for the CPU-only unit, computed beforehand with the unit number it will use.
    let pre_spec = UnitSpec { table_id: AI_TABLES[0], model_version: 1, miner: [7; 32], unit_no: 3, runs: 256 };
    let pre = std::sync::Arc::new(card.examples(&seeds_for(&pre_spec).unwrap()).unwrap());
    // One engine for the whole run: the slices are timed inside one loop, so a unit never overlaps an engine load.
    let rarity: i64 = 12 * 65_536;
    let mut engine = engine_loader::NativeEngine::load(&lib, key.0, key.1, 1, rarity).unwrap();
    let batch = 65_536usize;
    let mut seeds = vec![[0u8; 32]; batch];
    let mut out = vec![swanomaly_tsf::EngineResult::default(); batch];
    let mut counter = 0u64;
    let mut run_slice = |engine: &mut engine_loader::NativeEngine| -> f64 {
        let start = Instant::now();
        let mut done = 0u64;
        while start.elapsed() < SLICE {
            for s in &mut seeds {
                counter += 1;
                s[..8].copy_from_slice(&counter.to_le_bytes());
            }
            engine.run_batch(&seeds, rarity, &mut out).unwrap();
            done += batch as u64;
        }
        done as f64 / start.elapsed().as_secs_f64()
    };
    let _ = run_slice(&mut engine); // warm-up
    let events = [(20usize, Kind::Full, 1u64), (40, Kind::CardOnly, 2), (60, Kind::CpuOnly, 3), (80, Kind::Full, 4)];
    let mut rates = Vec::new();
    let mut handles = Vec::new();
    for i in 0..SLICES {
        if let Some(&(_, kind, no)) = events.iter().find(|e| e.0 == i) {
            let (c, m, p) = (card.clone(), model.clone(), pre.clone());
            handles.push(std::thread::spawn(move || (i, kind, one_unit(&c, &m, kind, no, &p))));
        }
        rates.push(run_slice(&mut engine));
    }
    let lengths: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let mut quiet: Vec<f64> =
        (0..SLICES).filter(|i| events.iter().all(|e| *i < e.0 || *i >= e.0 + 6)).map(|i| rates[i]).collect();
    let base = median(&mut quiet);
    println!("TIMELINE {name}: baseline {base:.0} attempts/s from {} quiet slices", quiet.len());
    for (i, kind, secs) in lengths {
        let frac = |a: usize, b: usize| {
            rates[i + a..=(i + b).min(SLICES - 1)].iter().sum::<f64>() / ((b - a + 1) as f64 * base)
        };
        let lost: f64 = (0..10).map(|k| (base - rates[(i + k).min(SLICES - 1)]).max(0.0)).sum::<f64>() / (10.0 * base);
        let disturbed = (0..10).filter(|k| rates[(i + k).min(SLICES - 1)] < 0.95 * base).count();
        println!(
            "TIMELINE {name} slice {i} {kind:?}: unit took {secs:.2} s; rate after start 0-1 {:.3}, 2-3 {:.3}, 4-5 {:.3}, 6-7 {:.3} of baseline; lost {:.1} % of 10 slices; {disturbed} disturbed slices",
            frac(0, 1),
            frac(2, 3),
            frac(4, 5),
            frac(6, 7),
            lost * 100.0,
        );
    }
    println!(
        "TIMELINE {name} raw (attempts/s per 2 s slice): {:?}",
        rates.iter().map(|r| r.round() as u64).collect::<Vec<_>>()
    );
}

#[test]
#[ignore = "needs a CUDA card, the CUDA engine libraries and the training library; runs about 9 minutes"]
fn one_unit_next_to_mining_in_time() {
    let card =
        std::sync::Arc::new(GpuTrainer::load(&env_path("SWN_TRAIN_GPU_LIB"), 0).expect("the training library loads"));
    timeline("SPA-02", "SWN_MINE_LIB_SPA02", (8002, 1), &card);
    timeline("FIN-01", "SWN_MINE_LIB_FIN01", (15001, 1), &card);
}
