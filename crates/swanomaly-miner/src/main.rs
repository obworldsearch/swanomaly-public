//! `swanomaly-miner`: the command-line Swanomaly Miner (§12.1) over the `swanomaly_miner` library, which
//! the desktop app (§17.3) drives too.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use clap::{Parser, Subcommand};
use engine_loader::NativeEngine;
use miner_core::{engine_for, self_test};

use swanomaly_miner::config::{Config, Threads};
use swanomaly_miner::{MinerStatus, Settings, TEST_RARITY, benchmark_library, default_cache, mine};

#[derive(Parser)]
#[command(name = "swanomaly-miner", version, about = "Swanomaly Miner: useful-work mining for the Swanomaly chain")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Configuration file (§12.8).
    #[arg(long)]
    config: Option<PathBuf>,
    /// Node gRPC endpoint, for example `http://127.0.0.1:28546` (overrides `[node] endpoint`).
    #[arg(long)]
    node: Option<String>,
    /// Payout address (overrides `[wallet] payout_address`).
    #[arg(long)]
    payout: Option<String>,
    /// Worker threads (overrides `[devices] cpu.threads`).
    #[arg(long)]
    threads: Option<usize>,
    /// Attempts per thread between two checks for a new template.
    #[arg(long, default_value_t = 8)]
    batch: usize,
    /// Exit after publishing this many blocks.
    #[arg(long)]
    blocks: Option<u64>,
    /// A table package (`.aurpkg`), repeatable; verified like a downloaded one.
    #[arg(long = "package")]
    packages: Vec<PathBuf>,
    /// Package source (CDN or mirror, `https://…` or `file://…`), repeatable; adds to `[packages] sources`.
    #[arg(long = "package-source")]
    package_sources: Vec<String>,
    /// Package cache directory (overrides `[packages] cache`).
    #[arg(long)]
    packages_cache: Option<PathBuf>,
    /// Release public key (hex) packages must be signed with (overrides `[packages] release_key`).
    #[arg(long)]
    release_key: Option<String>,
    /// Mine only with engines from packages, never the built-in reference engines.
    #[arg(long)]
    no_builtin: bool,
    /// Mine on the GPU with the package's CUDA engine (the CPU engine is the fallback).
    #[arg(long)]
    gpu: bool,
    /// With `--gpu`: mine on the GPU only; a table without a usable CUDA engine is left to other miners instead of mined on the CPU.
    #[arg(long, requires = "gpu")]
    gpu_only: bool,
    /// CUDA index of the GPU for `--gpu` (0 is the first).
    #[arg(long, default_value_t = 0)]
    gpu_device: u32,
    /// Mine for a pool: its address (overrides `[wallet] pool_address`). The miner then accepts only templates that pay exactly this
    /// address, tells the pool its worker address (`--payout`) and sends pool shares to it.
    #[arg(long)]
    pool: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Benchmark mode (§12.4): attempts per second of a built-in engine.
    Benchmark {
        /// Table id.
        #[arg(long, default_value_t = 1011)]
        table: u32,
        /// Table version.
        #[arg(long, default_value_t = 1)]
        version: u32,
        /// Duration in seconds.
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        /// Worker threads (default: all cores).
        #[arg(long)]
        threads: Option<usize>,
        /// Benchmark this engine library (C ABI v1) instead of the built-in engine.
        #[arg(long)]
        engine: Option<PathBuf>,
        /// Device index of the engine library: 0 is the CPU, 1 the first GPU (needs a CUDA engine).
        #[arg(long, default_value_t = 0)]
        device: u32,
    },
    /// Checks an engine against all of its golden vectors (§9.8, §12.9): the built-in engine,
    /// or an engine library with `--engine`.
    SelfTest {
        /// Engine library (C ABI v1).
        #[arg(long)]
        engine: Option<PathBuf>,
        /// Table id.
        #[arg(long, default_value_t = 1011)]
        table: u32,
        /// Table version.
        #[arg(long, default_value_t = 1)]
        version: u32,
        /// Golden vectors file of the table (`tables/<code>/v<n>/golden/v<n>.json`): checks a library of any table, not only the built-in ATM-11.
        #[arg(long)]
        golden: Option<PathBuf>,
        /// Device index of the engine library: 0 is the CPU, 1 the first GPU (needs a CUDA engine).
        #[arg(long, default_value_t = 0)]
        device: u32,
    },
}

/// Resolves the command line and the configuration file into mining settings.
fn settings(cli: &Cli) -> anyhow::Result<Settings> {
    let file = match &cli.config {
        Some(path) => Some(
            toml::from_str::<Config>(
                &std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?,
            )
            .with_context(|| format!("parsing {}", path.display()))?,
        ),
        None => None,
    };
    if let Some(c) = &file {
        if let Some(g) = c.devices.gpu.as_ref().filter(|g| g.enabled) {
            tracing::info!(
                power_limit_w = ?g.power_limit_w,
                temp_limit_c = ?g.temp_limit_c,
                "GPU enabled: tables whose package carries a CUDA engine mine on the GPU; the power and temperature limits are applied by the desktop app"
            );
        }
        if !c.devices.cpu.enabled && !c.devices.gpu.as_ref().is_some_and(|g| g.enabled) && !cli.gpu {
            bail!("no device enabled: the CPU is disabled and no GPU is enabled");
        }
        if let Some(u) = &c.updates {
            tracing::info!(channel = ?u.channel, "update channel recorded; signed auto-updates are not active in this build");
        }
    }
    let endpoint = cli
        .node
        .clone()
        .or_else(|| file.as_ref().map(|c| c.node.endpoint.clone()))
        .context("no node endpoint: pass --node or set [node] endpoint")?;
    // Blocks and shares pay this address (a pool's address when the rig mines for a pool).
    let payout = cli
        .payout
        .clone()
        .or_else(|| file.as_ref().map(|c| c.wallet.payout_address.clone()))
        .context("no payout address: pass --payout or set [wallet] payout_address")?;
    let threads =
        cli.threads.map_or_else(|| file.as_ref().map_or(Threads::Auto, |c| c.devices.cpu.threads), Threads::Count);
    let threads = threads.validated().map_err(|e| anyhow::anyhow!("--threads: {e}"))?;
    ensure!(cli.batch > 0, "--batch must be at least 1");
    let section = file.as_ref().and_then(|c| c.packages.clone()).unwrap_or_default();
    let key_text = cli.release_key.clone().or(section.release_key);
    let release_key = key_text
        .map(|k| {
            if k == "devnet" {
                Ok(swanomaly_pkg::devnet_release_key().public_key())
            } else {
                hex::decode(&k).ok().and_then(|b| b.try_into().ok()).context("release key must be 32 bytes of hex")
            }
        })
        .transpose()?;
    let mut sources = section.sources;
    sources.extend(cli.package_sources.iter().cloned());
    Ok(Settings {
        endpoint,
        payout,
        threads: threads.resolve().max(1),
        batch: cli.batch,
        blocks: cli.blocks,
        cache: cli.packages_cache.clone().or(section.cache).unwrap_or_else(default_cache),
        sources,
        local_packages: cli.packages.clone(),
        release_key,
        builtin: section.builtin && !cli.no_builtin,
        pool: cli.pool.clone().or_else(|| file.as_ref().and_then(|c| c.wallet.pool_address.clone())),
        gpu: (cli.gpu || file.as_ref().is_some_and(|c| c.devices.gpu.as_ref().is_some_and(|g| g.enabled)))
            .then_some(cli.gpu_device),
        gpu_only: cli.gpu_only,
    })
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    match &cli.command {
        Some(Command::Benchmark { table, version, seconds, threads, engine, device }) => {
            let duration = Duration::from_secs(*seconds);
            let (attempts, took, what) = if let Some(path) = engine {
                let (n, took) = benchmark_library(path, (*table, *version), duration, *device)?;
                (n, took, path.display().to_string())
            } else {
                let threads = match threads {
                    Some(n) => Threads::Count(*n).validated().map_err(|e| anyhow::anyhow!("--threads: {e}"))?.resolve(),
                    None => Threads::Auto.resolve(),
                };
                (
                    miner_core::benchmark(*table, *version, threads, duration)?,
                    duration,
                    format!("built-in, {threads} threads"),
                )
            };
            let per_s = u128::from(attempts) * 1_000_000 / took.as_micros().max(1);
            println!(
                "table {table} v{version} ({what}): {attempts} attempts in {} ms = {per_s} attempts/s",
                took.as_millis()
            );
            Ok(())
        }
        Some(Command::SelfTest { engine, table, version, golden, device }) => {
            let key = (*table, *version);
            let (ok, n) = match (engine, golden) {
                (Some(path), Some(file)) => {
                    let vectors = miner_core::parse_golden(&std::fs::read_to_string(file)?)?;
                    miner_core::self_test_with(
                        &mut NativeEngine::load(path, key.0, key.1, *device, TEST_RARITY)?,
                        &vectors,
                        usize::MAX,
                    )?
                }
                (Some(path), None) => {
                    self_test(&mut NativeEngine::load(path, key.0, key.1, *device, TEST_RARITY)?, usize::MAX)?
                }
                (None, _) => self_test(engine_for(key.0, key.1)?.as_mut(), usize::MAX)?,
            };
            println!("table {table} v{version}: {ok}/{n} golden vectors");
            ensure!(ok == n, "engine does not match the reference simulator");
            Ok(())
        }
        None => {
            let status = Arc::new(Mutex::new(MinerStatus::default()));
            let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
            let result = runtime.block_on(async {
                // A miner that was connected and loses its node (restart, network drop) reconnects with a growing
                // pause (2 s up to 30 s) instead of exiting; a failure before the first connection (wrong endpoint,
                // bad address) still ends the process at once, so a misconfiguration is not hidden by retries.
                let mut pause = 2u64;
                let mut connected_once = false;
                loop {
                    let s = settings(&cli)?;
                    let ctrl_c = async {
                        let _ = tokio::signal::ctrl_c().await;
                    };
                    let Err(e) = mine(s, ctrl_c, Arc::clone(&status)).await else { return Ok(()) };
                    // A template that pays another address is a configuration or trust problem, never a network drop: stop, do not retry.
                    if e.downcast_ref::<swanomaly_miner::TemplateRefused>().is_some() {
                        return Err(e);
                    }
                    connected_once |= status.lock().is_ok_and(|st| st.network.is_some());
                    if !connected_once {
                        return Err(e);
                    }
                    eprintln!("miner stopped: {e:#}; reconnecting in {pause} s (Ctrl-C to quit)");
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => return Ok(()),
                        () = tokio::time::sleep(std::time::Duration::from_secs(pause)) => {}
                    }
                    pause = (pause * 2).min(30);
                }
            });
            // A probe or a download still running on a blocking thread must not hold the process after Ctrl-C.
            runtime.shutdown_timeout(Duration::from_secs(2));
            result
        }
    }
}
