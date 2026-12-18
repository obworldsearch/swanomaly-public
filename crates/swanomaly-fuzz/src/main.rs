//! `swanomaly-fuzz`: fuzzes every target (or the chosen ones) for a bounded time, writes each
//! distinct failing input to `<out>/<target>/crash-<n>.bin` and fails if there is any (ADR 0058).
//! `--replay FILE` runs one input through the chosen targets.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;

use swanomaly_fuzz::targets::{Harness, targets};
use swanomaly_fuzz::{Budget, Rng, execute, fuzz, install_quiet_hook, record_aborts_in};

#[derive(Parser)]
#[command(name = "swanomaly-fuzz", about = "Bounded-time fuzzing of the decoders of untrusted input (ADR 0058)")]
struct Cli {
    /// Seconds per target.
    #[arg(long, default_value_t = 30)]
    seconds: u64,
    /// Only this target, repeatable (see `--list`).
    #[arg(long = "target")]
    targets: Vec<String>,
    /// Random seed (default: the clock); printed so a run can be repeated.
    #[arg(long)]
    seed: Option<u64>,
    /// Directory for failing inputs.
    #[arg(long, default_value = "target/fuzz")]
    out: PathBuf,
    /// Run this input file through the targets instead of fuzzing.
    #[arg(long)]
    replay: Option<PathBuf>,
    /// List the targets and exit.
    #[arg(long)]
    list: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let harness = Arc::new(Harness::new()?);
    let all = targets(&harness);
    for wanted in &cli.targets {
        anyhow::ensure!(all.iter().any(|t| t.name == wanted), "unknown target {wanted} (see --list)");
    }
    let chosen: Vec<_> =
        all.iter().filter(|t| cli.targets.is_empty() || cli.targets.iter().any(|n| n == t.name)).collect();
    if cli.list {
        for t in &chosen {
            println!("{} ({} seeds)", t.name, t.seeds.len());
        }
        return Ok(());
    }
    install_quiet_hook();
    if let Some(path) = &cli.replay {
        let input = std::fs::read(path)?;
        let mut failed = 0usize;
        for t in &chosen {
            match execute(t, &input) {
                Ok(outcome) => println!("{}: {outcome:?}", t.name),
                Err(message) => {
                    failed += 1;
                    println!("{}: FAILED {message}", t.name);
                }
            }
        }
        anyhow::ensure!(failed == 0, "{failed} target(s) failed on {}", path.display());
        return Ok(());
    }
    let seed = cli.seed.unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs())
    });
    // A release build aborts on a panic (production profile): keep the input that was running, so that an abort can be replayed.
    record_aborts_in(cli.out.join("aborts"));
    println!(
        "swanomaly-fuzz: seed {seed}, {} s per target, {} targets, panic = {}",
        cli.seconds,
        chosen.len(),
        if cfg!(panic = "abort") { "abort" } else { "unwind" }
    );
    let mut failures = 0usize;
    for (i, t) in (1u64..).zip(&chosen) {
        let mut rng = Rng::new(seed ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let report = fuzz(t, &mut rng, Budget::Until(Instant::now() + Duration::from_secs(cli.seconds)));
        println!(
            "{:<22} {:>10} execs {:>9} accepted  corpus {:>3}  failures {}",
            report.name,
            report.execs,
            report.accepted,
            report.corpus,
            report.crashes.len()
        );
        if !report.crashes.is_empty() {
            let dir = cli.out.join(report.name);
            std::fs::create_dir_all(&dir)?;
            for (n, c) in report.crashes.iter().enumerate() {
                let path = dir.join(format!("crash-{n}.bin"));
                std::fs::write(&path, &c.input)?;
                println!("  FAILURE {}: {}", path.display(), c.message.replace('\n', " "));
            }
        }
        failures += report.crashes.len();
    }
    anyhow::ensure!(failures == 0, "{failures} distinct failure(s); replay with --replay <file> --target <name>");
    println!("swanomaly-fuzz: no failure");
    Ok(())
}
