//! Private measurement behind the event levels of `tables.rs` (ADR 0130): for each level-task table, the cost of one run on one CPU thread and
//! the distribution of the final statistic, so that a level giving about one positive run in ten can be written down.
//!
//! `ai_levels [runs per table] [threads]`  (private platform only; prints, decides nothing)
#![allow(
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::float_arithmetic,
    clippy::indexing_slicing,
    reason = "a private measurement harness"
)]

use std::time::Instant;

use swanomaly_mined_train::tables::{LEVELS, Probe, probe_for};
use swanomaly_primitives::hash::tagged_hash_parts;

fn seed(table: u32, i: u64) -> [u8; 32] {
    tagged_hash_parts("swanomaly/v1/ai-levels-2026-12-07", &[&table.to_le_bytes(), &i.to_le_bytes()])
}

fn round2(x: i64) -> i64 {
    // two significant digits
    if x < 100 {
        return x.max(1);
    }
    let digits = (x as f64).log10().floor() as u32;
    let unit = 10i64.pow(digits - 1);
    (x + unit / 2) / unit * unit
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let runs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(2_000);
    let threads: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(8);
    for (table, _) in LEVELS {
        // Cost: 24 runs on this thread.
        let started = Instant::now();
        let n = 24u64;
        for i in 0..n {
            let _ = probe_for(table, &seed(table, 1_000_000 + i));
        }
        let per_run = started.elapsed().as_secs_f64() / n as f64;
        // Distribution: `runs` runs on `threads` threads.
        let all: Vec<Option<Probe>> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..threads)
                .map(|k| {
                    s.spawn(move || {
                        (0..runs)
                            .filter(|i| i % threads == k)
                            .map(|i| probe_for(table, &seed(table, i)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let failed = all.iter().filter(|p| p.is_none()).count();
        let probes: Vec<Probe> = all.into_iter().flatten().collect();
        if probes.is_empty() {
            println!("table {table}: every run failed");
            continue;
        }
        let mut fin: Vec<i64> = probes.iter().map(|p| p.fin).collect();
        fin.sort_unstable();
        let q = |p: f64| fin[((fin.len() as f64 - 1.0) * p) as usize];
        let (q50, q90, q95, q99) = (q(0.5), q(0.9), q(0.95), q(0.99));
        let level = round2(q90);
        let rate = fin.iter().filter(|v| **v >= level).count() as f64 / fin.len() as f64;
        let mut run_sorted: Vec<i64> = probes.iter().map(|p| p.running).collect();
        run_sorted.sort_unstable();
        println!(
            "table {table}: failed runs {failed} of {runs}; one run {:.4} s ({:.0} runs/s per thread); final stat q50 {q50} q90 {q90} q95 {q95} q99 {q99}; level (q90, 2 digits) {level} -> positive rate {:.3}; running at mid q50 {} q90 {}; min {} max {}",
            per_run,
            1.0 / per_run,
            rate,
            run_sorted[run_sorted.len() / 2],
            run_sorted[run_sorted.len() * 9 / 10],
            fin[0],
            fin[fin.len() - 1],
        );
    }
}
