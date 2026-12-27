//! `swanomaly-miner`: the command-line Swanomaly Miner (§12.1) over the `swanomaly_miner` library, which
//! the desktop app (§17.3) drives too.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use clap::{Parser, Subcommand};
use engine_loader::NativeEngine;
use miner_core::{engine_for, self_test};

use swanomaly_miner::config::{Config, Mode, Threads};
use swanomaly_miner::node::{self, LocalNode, NodeSettings};
use swanomaly_miner::{MinerStatus, Settings, TEST_RARITY, benchmark_library, default_cache, mine};

#[derive(Parser)]
#[command(name = "swanomaly-miner", version, about = "Swanomaly Miner: useful-work mining for the Swanomaly chain")]
#[allow(clippy::struct_excessive_bools, reason = "one independent command-line flag each")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Configuration file (§12.8).
    #[arg(long)]
    config: Option<PathBuf>,
    /// Node gRPC endpoint, for example `http://127.0.0.1:28546` (overrides `[node] endpoint`).
    #[arg(long)]
    node: Option<String>,
    /// Run a full node on this computer and mine on it: it checks every block itself. Without this flag the miner uses the
    /// node given by `--node`. It does not make the model learn more or faster: every node computes the same single training
    /// step per block.
    #[arg(long, conflicts_with_all = ["node", "pool"])]
    local_node: bool,
    /// With `--local-node`: directory with `genesis.json`, `peers.txt` and `real-data/` (default: `network` next to the miner).
    #[arg(long, requires = "local_node")]
    network_dir: Option<PathBuf>,
    /// With `--local-node`: the node program (default: `swanomaly-node` next to the miner).
    #[arg(long, requires = "local_node")]
    node_bin: Option<PathBuf>,
    /// With `--local-node`: where the node keeps its database.
    #[arg(long, requires = "local_node")]
    node_data: Option<PathBuf>,
    /// With `--local-node`: a peer to connect to, with its `/p2p/<peer id>` suffix, repeatable; adds to `peers.txt`.
    #[arg(long = "peer", requires = "local_node")]
    peers: Vec<String>,
    /// With `--local-node`: accept peers on this address, e.g. `/ip4/0.0.0.0/tcp/28600`.
    #[arg(long, requires = "local_node")]
    node_listen: Option<String>,
    /// With `--local-node`: keep every block body instead of the recent ones only.
    #[arg(long, requires = "local_node")]
    node_archive: bool,
    /// With `--local-node`: fast sync at this trusted block, `<height>:<hash>`.
    #[arg(long, requires = "local_node")]
    node_fast_sync: Option<String>,
    /// With `--local-node`: the published genesis hash, checked against the genesis file.
    #[arg(long, requires = "local_node")]
    genesis_hash: Option<String>,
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
    /// Which devices mine: `auto` (measures processor, cards and both for each table, keeps the fastest), `cpu` (Intel or AMD processor only), `gpu`
    /// (NVIDIA cards only) or `cpu+gpu` (both at the same time). Mining on several cards is experimental. Default: `cpu`, or what the configuration file says.
    #[arg(long, conflicts_with_all = ["gpu", "gpu_only"])]
    mode: Option<Mode>,
    /// Mine on the GPU with the package's CUDA engine (the CPU engine is the fallback).
    #[arg(long)]
    gpu: bool,
    /// With `--gpu`: mine on the GPU only; a table without a usable CUDA engine is left to other miners instead of mined on the CPU.
    #[arg(long, requires = "gpu")]
    gpu_only: bool,
    /// CUDA index of a card to mine on (0 is the first), repeatable or comma-separated. Default: every NVIDIA card. Several cards: experimental.
    #[arg(long, value_delimiter = ',')]
    gpu_device: Vec<u32>,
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
        if !c.devices.cpu.enabled
            && !c.devices.gpu.as_ref().is_some_and(|g| g.enabled)
            && !cli.gpu
            && c.devices.mode.is_none()
            && cli.mode.is_none()
        {
            bail!("no device enabled: the CPU is disabled and no GPU is enabled");
        }
        if let Some(u) = &c.updates {
            tracing::info!(channel = ?u.channel, "update channel recorded; signed auto-updates are not active in this build");
        }
    }
    // With a local node the endpoint is the one of the node the miner starts.
    let endpoint = if cli.local_node {
        String::new()
    } else {
        cli.node
            .clone()
            .or_else(|| file.as_ref().map(|c| c.node.endpoint.clone()))
            .context("no node endpoint: pass --node or set [node] endpoint")?
    };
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
    let mode = mode_of(cli, file.as_ref());
    let gpus = if mode == Mode::Cpu {
        Vec::new()
    } else {
        let configured =
            file.as_ref().and_then(|c| c.devices.gpu.as_ref()).map_or_else(Vec::new, |g| g.devices.clone());
        cards_of(
            if cli.gpu_device.is_empty() { configured } else { cli.gpu_device.clone() },
            swanomaly_miner::nvidia_cards,
        )
    };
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
        // Packages given on the command line first, then those shipped with the download.
        local_packages: cli
            .packages
            .iter()
            .cloned()
            .chain(node::bundled_packages(&cli.network_dir.clone().unwrap_or_else(node::default_network_dir)))
            .collect(),
        release_key,
        builtin: section.builtin && !cli.no_builtin,
        pool: cli.pool.clone().or_else(|| file.as_ref().and_then(|c| c.wallet.pool_address.clone())),
        gpus,
        gpu_only: mode == Mode::Gpu,
        simultaneous: mode == Mode::CpuGpu,
    })
}

/// The mode asked for: `--mode`, then the older flags, then the configuration file.
fn mode_of(cli: &Cli, file: Option<&Config>) -> Mode {
    if let Some(mode) = cli.mode.or_else(|| file.and_then(|c| c.devices.mode).filter(|_| !cli.gpu)) {
        return mode;
    }
    let card = file.is_some_and(|c| c.devices.gpu.as_ref().is_some_and(|g| g.enabled));
    let processor = file.is_none_or(|c| c.devices.cpu.enabled);
    if cli.gpu_only || (card && !processor && !cli.gpu) {
        Mode::Gpu
    } else if cli.gpu || card {
        Mode::Auto
    } else {
        Mode::Cpu
    }
}

/// The cards to mine on: those asked for, else every card the driver reports, else card 0 (the engine then says why it cannot be used).
fn cards_of(mut asked: Vec<u32>, detected: impl FnOnce() -> Vec<u32>) -> Vec<u32> {
    if asked.is_empty() {
        asked = detected();
    }
    if asked.is_empty() {
        asked.push(0);
    }
    asked.sort_unstable();
    asked.dedup();
    asked
}

fn node_settings(cli: &Cli) -> NodeSettings {
    NodeSettings {
        binary: cli.node_bin.clone().unwrap_or_else(node::default_binary),
        network_dir: cli.network_dir.clone().unwrap_or_else(node::default_network_dir),
        data_dir: cli.node_data.clone().unwrap_or_else(node::default_data_dir),
        peers: cli.peers.clone(),
        listen: cli.node_listen.clone(),
        prune: !cli.node_archive,
        fast_sync: cli.node_fast_sync.clone(),
        genesis_hash: cli.genesis_hash.clone(),
        help: None,
    }
}

/// `--local-node`: starts the node, mines on it, stops it.
fn mine_locally(cli: &Cli) -> anyhow::Result<()> {
    // Wrong mining settings are refused before the node is started.
    settings(cli)?;
    let mut local = LocalNode::start(&node_settings(cli))?;
    let status = Arc::new(Mutex::new(MinerStatus::default()));
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let result = runtime.block_on(node::mine_with_node(&local, || settings(cli), ctrl_c, status));
    runtime.shutdown_timeout(Duration::from_secs(2));
    local.stop();
    result
}

#[allow(clippy::too_many_lines, reason = "start-up in one place: options, checks, then the mining loop")]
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
        None if cli.local_node => mine_locally(&cli),
        None => {
            let status = Arc::new(Mutex::new(MinerStatus::default()));
            let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
            let result = runtime.block_on(async {
                // A miner that was connected and loses its node (restart, network drop) reconnects with a growing
                // pause (2 s up to 30 s, back to 2 s after a connection that had work) instead of exiting; a failure before the first connection (wrong endpoint,
                // bad address) still ends the process at once, so a misconfiguration is not hidden by retries. One exception: a miner for a pool that cannot
                // be reached waits for it.
                let mut pause = swanomaly_miner::launch::RECONNECT_PAUSE;
                let mut connected_once = false;
                // The public node of the mainnet has others to fall back on: each new connection goes to the next one.
                let mut attempt = 0usize;
                loop {
                    let mut s = settings(&cli)?;
                    let configured = s.endpoint.clone();
                    let nodes = swanomaly_miner::launch::mainnet_nodes();
                    s.endpoint = swanomaly_miner::launch::node_to_dial(&nodes, &configured, swanomaly_miner::launch::run_seed(), attempt);
                    attempt += 1;
                    let current = s.endpoint.clone();
                    let for_pool = s.pool.is_some();
                    let behind = std::sync::atomic::AtomicBool::new(false);
                    let stop = async {
                        tokio::select! {
                            _ = tokio::signal::ctrl_c() => {}
                            () = swanomaly_miner::launch::left_behind(&nodes, &current, swanomaly_miner::launch::LAG_CHECK_EVERY) => {
                                behind.store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                        }
                    };
                    let e = match mine(s, stop, Arc::clone(&status)).await {
                        Err(e) => e,
                        Ok(()) if behind.load(std::sync::atomic::Ordering::Relaxed) => anyhow::anyhow!("{current} is behind the chain"),
                        Ok(()) => return Ok(()),
                    };
                    // A template that pays another address is a configuration or trust problem, never a network drop: stop, do not retry.
                    if e.downcast_ref::<swanomaly_miner::TemplateRefused>().is_some() {
                        return Err(e);
                    }
                    connected_once |= status.lock().is_ok_and(|st| st.network.is_some());
                    let waiting = for_pool && swanomaly_miner::launch::pool_unreachable(&current, &e);
                    if !connected_once && !waiting && attempt >= swanomaly_miner::launch::nodes_to_try(&nodes, &configured) {
                        return Err(e);
                    }
                    // The status is that of the connection that ended: a height in it means work was received.
                    let had_work = status.lock().is_ok_and(|st| st.height.is_some());
                    let wait = swanomaly_miner::launch::reconnect_pause(&mut pause, had_work);
                    if waiting {
                        eprintln!(
                            "the pool at {current} cannot be reached: {e:#}; trying again in {} s. Check the pool URL if this goes on (Ctrl-C to quit)",
                            wait.as_secs()
                        );
                    } else {
                        eprintln!("miner stopped: {e:#}; reconnecting in {} s (Ctrl-C to quit)", wait.as_secs());
                    }
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => return Ok(()),
                        () = tokio::time::sleep(wait) => {}
                    }
                }
            });
            // A probe or a download still running on a blocking thread must not hold the process after Ctrl-C.
            runtime.shutdown_timeout(Duration::from_secs(2));
            result
        }
    }
}

#[cfg(test)]
mod mode_tests {
    use super::*;

    fn parsed(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("swanomaly-miner").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn each_mode_reads_from_the_command_line() {
        for (args, mode) in [
            (&[][..], Mode::Cpu),
            (&["--mode", "auto"][..], Mode::Auto),
            (&["--mode", "cpu"][..], Mode::Cpu),
            (&["--mode", "gpu"][..], Mode::Gpu),
            (&["--mode", "cpu+gpu"][..], Mode::CpuGpu),
            (&["--gpu"][..], Mode::Auto),
            (&["--gpu", "--gpu-only"][..], Mode::Gpu),
        ] {
            assert_eq!(mode_of(&parsed(args), None), mode, "{args:?}");
        }
        assert!(Cli::try_parse_from(["swanomaly-miner", "--mode", "cpu", "--gpu"]).is_err());
        assert!(Cli::try_parse_from(["swanomaly-miner", "--mode", "fast"]).is_err());
    }

    #[test]
    fn a_configuration_file_saves_the_choice() {
        let file = |devices: &str| -> Config {
            toml::from_str(&format!(
                "[node]\nendpoint = \"http://x\"\n[wallet]\npayout_address = \"a\"\n[devices]\n{devices}"
            ))
            .unwrap()
        };
        assert_eq!(mode_of(&parsed(&[]), Some(&file("mode = \"cpu+gpu\""))), Mode::CpuGpu);
        assert_eq!(mode_of(&parsed(&["--mode", "cpu"]), Some(&file("mode = \"cpu+gpu\""))), Mode::Cpu);
        assert_eq!(
            mode_of(&parsed(&[]), Some(&file("cpu = { enabled = false }\ngpu = { enabled = true }"))),
            Mode::Gpu
        );
        assert_eq!(mode_of(&parsed(&[]), Some(&file("gpu = { enabled = true, devices = [1] }"))), Mode::Auto);
    }

    #[test]
    fn the_cards_are_those_asked_for_or_all_of_them() {
        let cli = parsed(&["--gpu-device", "2,0", "--gpu-device", "2"]);
        assert_eq!(cards_of(cli.gpu_device, Vec::new), [0, 2]);
        assert_eq!(cards_of(Vec::new(), || vec![0, 1, 2]), [0, 1, 2]);
        assert_eq!(cards_of(Vec::new(), Vec::new), [0]);
    }
}
