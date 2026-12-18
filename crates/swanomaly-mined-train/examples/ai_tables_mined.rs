//! Measurement of mined training on one level-task table (protocol: an internal working paper, written before any result).
//! Simulated miners compute units against the public model, the integer model service aggregates them, the
//! final models are scored once on a fresh test set and compared with a one-feature rule trained the same way.
//!
//! Usage: ai_tables_mined <table id> <miners> <rounds> <threads> <test-size-log2>
//! Private platform; floats are used only to print and to bootstrap, never in the model.

#![allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    clippy::print_stdout,
    clippy::cast_possible_truncation,
    clippy::expect_used,
    clippy::doc_markdown,
    clippy::format_collect,
    clippy::too_many_arguments,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::marker::PhantomData;
use std::time::Instant;

use swanomaly_mined_train::UnitSpec;
use swanomaly_mined_train::intagg::{Defence, IntService, Round};
use swanomaly_mined_train::intnet::{Model, ONE, Shape};
use swanomaly_mined_train::tables::{Atm03Task, Atm04Task, Fin01Task, Phy12Task, Swx01Task, unit_runs};
use swanomaly_mined_train::task::{TrainTask, run_unit};
use swanomaly_primitives::hash::{Hash, tagged_hash_parts};

/// The one-feature rule's task: the ratio (feature 0) and the constant (feature 2), same label, same table.
struct OneFeature<T>(PhantomData<T>);
impl<T: TrainTask> TrainTask for OneFeature<T> {
    const TABLE_ID: u32 = T::TABLE_ID;
    const DIM: usize = 2;
    fn example(seed: &[u8; 32]) -> Option<(Vec<i32>, bool)> {
        let (f, y) = T::example(seed)?;
        Some((vec![f[0], f[2]], y))
    }
}

fn master_of(arg: &str) -> Hash {
    tagged_hash_parts("swanomaly/v1/mined-train/measure", &[arg.as_bytes()])
}

fn seed_of(master: &Hash, tag: &str, i: u64) -> [u8; 32] {
    tagged_hash_parts("swanomaly/v1/mined-train/measure-seed", &[master, tag.as_bytes(), &i.to_le_bytes()])
}

fn threads_run<T: Send>(n: u64, threads: usize, job: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let job = &job;
    let t = threads as u64;
    let mut out: Vec<(u64, T)> = std::thread::scope(|scope| {
        let hs: Vec<_> = (0..t)
            .map(|k| scope.spawn(move || (0..n).filter(|r| r % t == k).map(|r| (r, job(r))).collect::<Vec<_>>()))
            .collect();
        hs.into_iter().flat_map(|h| h.join().expect("worker")).collect()
    });
    out.sort_by_key(|(r, _)| *r);
    out.into_iter().map(|(_, v)| v).collect()
}

struct Config {
    name: &'static str,
    shape: Shape,
    lr: i64,
    one_feature: bool,
}

fn defence() -> Defence {
    Defence { clip: 4 * ONE, trim: (1, 4), tolerance: 0 }
}

fn examples<T: TrainTask + 'static>(master: &Hash, tag: &str, n: u64, threads: usize) -> Vec<(Vec<i32>, bool)> {
    threads_run(n, threads, |i| T::example(&seed_of(master, tag, i)).expect("run")).into_iter().collect()
}

fn train<T: TrainTask + 'static>(
    cfg: &Config,
    master: &Hash,
    miners: u64,
    rounds: u64,
    runs: u32,
    threads: usize,
    validation: Vec<(Vec<i32>, bool)>,
) -> (Model, usize, usize) {
    let init = Model::init(
        cfg.shape,
        &tagged_hash_parts("swanomaly/v1/mined-train/init-seed", &[master, cfg.name.as_bytes()]),
    );
    let mut svc = IntService::new(init, validation, defence());
    let (mut accepted, mut refused) = (0, 0);
    for r in 0..rounds {
        let model = svc.model().clone();
        let contributions: Vec<Vec<i64>> = threads_run(miners, threads, |m| {
            let miner = tagged_hash_parts("swanomaly/v1/mined-train/measure-miner", &[master, &m.to_le_bytes()]);
            let spec = UnitSpec {
                table_id: T::TABLE_ID,
                model_version: u32::try_from(r).unwrap_or(0),
                miner,
                unit_no: r,
                runs,
            };
            run_unit::<T>(&spec, &model).expect("unit").contribution
        });
        match svc.round(&contributions, cfg.lr) {
            Round::Accepted { .. } => accepted += 1,
            Round::RolledBack { .. } => refused += 1,
        }
    }
    (svc.model().clone(), accepted, refused)
}

fn sq_errors(model: &Model, set: &[(Vec<i32>, bool)]) -> Vec<f64> {
    set.iter()
        .map(|(x, y)| {
            let e = (model.predict(x) - if *y { ONE } else { 0 }) as f64 / ONE as f64;
            e * e
        })
        .collect()
}

/// Bootstrap 95 % interval of the mean of `d` (2,000 resamples, a fixed LCG: the interval is reproducible).
fn bootstrap(d: &[f64]) -> (f64, f64, f64) {
    let n = d.len();
    let mean = d.iter().sum::<f64>() / n as f64;
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut means: Vec<f64> = (0..2_000)
        .map(|_| {
            let mut s = 0.0;
            for _ in 0..n {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                s += d[(state >> 33) as usize % n];
            }
            s / n as f64
        })
        .collect();
    means.sort_by(f64::total_cmp);
    (mean, means[50], means[1_949])
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn measure<T: TrainTask + 'static>(label: &str, miners: u64, rounds: u64, threads: usize, test_n: u64) {
    let master = master_of(&format!("ai-all-tables-2026-12-07-{}", T::TABLE_ID));
    let runs = unit_runs(T::TABLE_ID);
    let t0 = Instant::now();
    let val_full = examples::<T>(&master, "val", 1 << 12, threads);
    let val_one: Vec<(Vec<i32>, bool)> = val_full.iter().map(|(f, y)| (vec![f[0], f[2]], *y)).collect();
    println!(
        "== {label} (table {}): unit {runs} runs, validation set {} examples, {:.0} s",
        T::TABLE_ID,
        val_full.len(),
        t0.elapsed().as_secs_f64()
    );
    let configs = [
        Config { name: "one-feature rule", shape: Shape { dim: 2, hidden: 0 }, lr: ONE / 2, one_feature: true },
        Config { name: "linear", shape: Shape { dim: T::DIM, hidden: 0 }, lr: ONE / 2, one_feature: false },
        Config { name: "network 3x8", shape: Shape { dim: T::DIM, hidden: 8 }, lr: ONE / 4, one_feature: false },
    ];
    let mut models = Vec::new();
    for cfg in &configs {
        let t = Instant::now();
        let (model, ok, bad) = if cfg.one_feature {
            train::<OneFeature<T>>(cfg, &master, miners, rounds, runs, threads, val_one.clone())
        } else {
            train::<T>(cfg, &master, miners, rounds, runs, threads, val_full.clone())
        };
        println!(
            "  trained {:<18} accepted {ok} refused {bad} in {:.0} s, model {}",
            cfg.name,
            t.elapsed().as_secs_f64(),
            hex(&model.hash()[..8])
        );
        models.push(model);
    }
    let test_full = examples::<T>(&master, "test", test_n, threads);
    let test_one: Vec<(Vec<i32>, bool)> = test_full.iter().map(|(f, y)| (vec![f[0], f[2]], *y)).collect();
    let positives = test_full.iter().filter(|(_, y)| *y).count();
    let prior = positives as f64 / test_full.len() as f64;
    let prior_brier = prior * (1.0 - prior);
    println!(
        "  test set: {} examples, {positives} positives ({prior:.3}), prior Brier {prior_brier:.5}",
        test_full.len()
    );
    let errs: Vec<Vec<f64>> =
        vec![sq_errors(&models[0], &test_one), sq_errors(&models[1], &test_full), sq_errors(&models[2], &test_full)];
    let mut skills = Vec::new();
    for (cfg, e) in configs.iter().zip(&errs) {
        let b = e.iter().sum::<f64>() / e.len() as f64;
        let skill = 1.0 - b / prior_brier;
        skills.push(skill);
        println!("  {:<18} Brier {b:.5}  skill vs prior {skill:+.4}", cfg.name);
    }
    let mut beyond = false;
    for i in 1..3 {
        let diff: Vec<f64> = errs[0].iter().zip(&errs[i]).map(|(r, m)| r - m).collect();
        let (m, lo, hi) = bootstrap(&diff);
        let verdict = if lo > 0.0 {
            beyond = true;
            "BETTER"
        } else if hi < 0.0 {
            "WORSE"
        } else {
            "no difference shown"
        };
        println!("  {} against the rule: Brier gain {m:+.5} (95 % {lo:+.5} to {hi:+.5}) -> {verdict}", configs[i].name);
    }
    let reading = if beyond {
        "LEARNS BEYOND THE RULE"
    } else if skills[0] >= 0.01 {
        "THE RULE IS ALL THERE IS"
    } else if skills.iter().all(|s| *s < 0.01) {
        "NOTHING TO LEARN"
    } else {
        "BETWEEN: a model above 0.01 but not shown better than the rule"
    };
    println!("  READING {label}: {reading}; total {:.0} s", t0.elapsed().as_secs_f64());
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let arg = |i: usize, d: &str| a.get(i).cloned().unwrap_or_else(|| d.to_string());
    let table: u32 = arg(1, "9001").parse().expect("table id");
    let miners: u64 = arg(2, "20").parse().expect("miners");
    let rounds: u64 = arg(3, "20").parse().expect("rounds");
    let threads: usize = arg(4, "10").parse().expect("threads");
    let test_n: u64 = 1 << arg(5, "14").parse::<u32>().expect("test log2");
    match table {
        1_003 => measure::<Atm03Task>("ATM-03", miners, rounds, threads, test_n),
        1_004 => measure::<Atm04Task>("ATM-04", miners, rounds, threads, test_n),
        9_001 => measure::<Swx01Task>("SWX-01", miners, rounds, threads, test_n),
        23_012 => measure::<Phy12Task>("PHY-12 v2", miners, rounds, threads, test_n),
        15_001 => measure::<Fin01Task>("FIN-01", miners, rounds, threads, test_n),
        other => panic!("table {other} is not a level task"),
    }
}
