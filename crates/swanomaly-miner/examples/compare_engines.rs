//! Compares a GPU engine with a CPU engine of the same table on many seeds, in ONE large GPU batch (so that every block of a block-per-attempt kernel is in
//! flight at once, which the 1,000 golden vectors do not exercise). The CPU engine runs a sample of the same seeds (every `stride`-th one).
//!
//! `compare_engines <cpu lib> <gpu lib> <table id> <version> <gpu seeds> <stride>`; prints `digests equal: a/b` and exits 1 on a mismatch.
use engine_loader::NativeEngine;
use std::path::Path;
use swanomaly_tsf::{Engine, EngineResult};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    anyhow::ensure!(
        a.len() == 7,
        "usage: compare_engines <cpu lib> <gpu lib> <table id> <version> <gpu seeds> <stride>"
    );
    let (id, version): (u32, u32) = (a[3].parse()?, a[4].parse()?);
    let (n, stride): (usize, usize) = (a[5].parse()?, a[6].parse()?);
    let rarity = 12 * 65_536_i64; // the miner benchmark rarity (BENCH_RARITY); only the digest is compared
    let mut cpu = NativeEngine::load(Path::new(&a[1]), id, version, 0, rarity)
        .map_err(|e| anyhow::anyhow!("load cpu engine: {e:?}"))?;
    let mut gpu = NativeEngine::load(Path::new(&a[2]), id, version, 1, rarity)
        .map_err(|e| anyhow::anyhow!("load gpu engine: {e:?}"))?;
    let seeds: Vec<[u8; 32]> = (0..n as u64)
        .map(|i| {
            let mut h = blake3::Hasher::new();
            h.update(b"compare-engines/v1");
            h.update(&i.to_le_bytes());
            *h.finalize().as_bytes()
        })
        .collect();
    let mut out = vec![EngineResult::default(); n];
    let t = std::time::Instant::now();
    gpu.run_batch(&seeds, rarity, &mut out).map_err(|e| anyhow::anyhow!("gpu batch: {e:?}"))?;
    println!("gpu: {n} attempts in {:.1} s", t.elapsed().as_secs_f64());
    let sample: Vec<usize> = (0..n).step_by(stride).collect();
    let s: Vec<[u8; 32]> = sample.iter().map(|&i| seeds[i]).collect();
    let mut o2 = vec![EngineResult::default(); s.len()];
    let t = std::time::Instant::now();
    cpu.run_batch(&s, rarity, &mut o2).map_err(|e| anyhow::anyhow!("cpu batch: {e:?}"))?;
    println!("cpu: {} attempts in {:.1} s", s.len(), t.elapsed().as_secs_f64());
    let equal = sample.iter().zip(&o2).filter(|(i, r)| out[**i].trace_digest == r.trace_digest).count();
    println!("digests equal: {equal}/{}", s.len());
    if equal != s.len() {
        std::process::exit(1);
    }
    Ok(())
}
