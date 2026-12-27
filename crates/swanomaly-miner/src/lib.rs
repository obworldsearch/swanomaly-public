//! # swanomaly-miner
//!
//! Swanomaly Miner (§12.1), used by the command line and the desktop app (§17.3). It subscribes to work from a node over gRPC (Swanomaly Work
//! Protocol, §12.2) and runs the drawn table's engine on every core with nonces from the OS CSPRNG. A winning attempt is public from the
//! start (ADR 0139): a share goes to the node as soon as it is found, a block is published with its nonce in the header, and every node
//! replays what it receives. There is no committee, no gateway and nothing to seal.

pub mod config;
pub mod launch;
pub mod node;
mod packages;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tonic::metadata::MetadataValue;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};

/// How long the link to a node may stay silent before the miner treats it as dead (review 2026-12-19, M-2). tonic sets no timeout by
/// default, so a node behind a dropped NAT entry, or one that accepts a connection and never answers, would leave a miner idle for ever.
#[derive(Debug, Clone, Copy)]
pub struct LinkTimeouts {
    /// TCP connection and handshake.
    pub connect: Duration,
    /// A call, until the node's answer (for the work stream: until the stream is open; the stream itself is not cut).
    pub request: Duration,
    /// Interval of the HTTP/2 PING that keeps a quiet connection alive and shows a dead one (also while no call is open).
    pub keep_alive_interval: Duration,
    /// How long a PING may stay unanswered before the connection is closed.
    pub keep_alive_timeout: Duration,
    /// TCP keep-alive probes.
    pub tcp_keepalive: Duration,
}

impl Default for LinkTimeouts {
    fn default() -> LinkTimeouts {
        LinkTimeouts {
            connect: Duration::from_secs(10),
            request: Duration::from_secs(30),
            keep_alive_interval: Duration::from_secs(30),
            keep_alive_timeout: Duration::from_secs(10),
            tcp_keepalive: Duration::from_secs(30),
        }
    }
}

/// A gRPC channel to a node or a Gateway. `https://` endpoints (the public testnet and mainnet ones sit behind a TLS
/// proxy) are checked against the operating system's trust store, like the package downloads (§22.3, no bundled roots);
/// `http://` endpoints (a local node, the `WireGuard` network) stay plain. Timeouts and keep-alive are [`LinkTimeouts::default`].
pub async fn connect_channel(url: &str) -> anyhow::Result<Channel> {
    connect_channel_with(url, &LinkTimeouts::default()).await
}

/// [`connect_channel`] with the timeouts of the caller.
pub async fn connect_channel_with(url: &str, timeouts: &LinkTimeouts) -> anyhow::Result<Channel> {
    let mut endpoint = Endpoint::from_shared(url.to_string())?
        .connect_timeout(timeouts.connect)
        .timeout(timeouts.request)
        .tcp_keepalive(Some(timeouts.tcp_keepalive))
        .http2_keep_alive_interval(timeouts.keep_alive_interval)
        .keep_alive_timeout(timeouts.keep_alive_timeout)
        .keep_alive_while_idle(true);
    if url.starts_with("https://") {
        endpoint = endpoint.tls_config(ClientTlsConfig::new().with_native_roots())?;
    }
    Ok(endpoint.connect().await?)
}

use engine_loader::NativeEngine;
use miner_core::{
    MAX_POOL_SHARE_BITS, MinerError, ShareHit, Stats, Winning, Work, assemble, engine_for, golden_vectors,
    search_with_pool_shares, search_with_shares, self_test, share_of,
};
use swanomaly_primitives::block::Template;
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::delta::Held;
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_client::NodeClient;
use swanomaly_rpc::grpc::pb::pool_client::PoolClient;
use swanomaly_tsf::Engine;

use crate::config::Threads;
use crate::packages::Packages;

/// Library engines get batches this many times larger than built-in workers: the batch tail,
/// where finished cores wait for the last attempts, stays under 2% of device time (§12.4) while a
/// batch still ends well within the 2 s template switch of §12.9.
const NATIVE_BATCH_FACTOR: usize = 4;

/// Golden vectors an engine must reproduce before it mines a table (§12.4).
const STARTUP_GOLDEN: usize = 16;

/// Rarity used to initialise an engine library for tests and benchmarks: the share floor the
/// built-in calibration covers.
pub const TEST_RARITY: i64 = 8 * 65_536;

/// Rarity of the benchmark: 12 bits, so that on a device the CPU re-execution of hits (1 attempt in 256 at the share rarity) does not dominate, as it would at the 8 bits of `TEST_RARITY`.
const BENCH_RARITY: i64 = 12 * 65_536;

/// Runs random attempts through an engine library for at least `duration` on `device` (0 = the CPU, `k` = GPU `k - 1`); returns the attempts done and the time they took.
pub fn benchmark_library(
    path: &std::path::Path,
    key: (u32, u32),
    duration: Duration,
    device: u32,
) -> anyhow::Result<(u64, Duration)> {
    let mut engine = NativeEngine::load(path, key.0, key.1, device, BENCH_RARITY)?;
    let threads = Threads::Auto.resolve();
    // A device needs tens of thousands of attempts in flight.
    let batch = if device == 0 { threads * 8 * NATIVE_BATCH_FACTOR } else { 65_536 };
    let mut seeds = vec![[0u8; 32]; batch];
    let mut out = vec![swanomaly_tsf::EngineResult::default(); batch];
    let start = Instant::now();
    let mut done = 0u64;
    let mut counter = 0u64;
    while start.elapsed() < duration {
        for s in &mut seeds {
            counter += 1;
            s[..8].copy_from_slice(&counter.to_le_bytes());
        }
        engine.run_batch(&seeds, BENCH_RARITY, &mut out)?;
        done += batch as u64;
    }
    Ok((done, start.elapsed()))
}

/// Resolved mining settings.
pub struct Settings {
    /// Node gRPC endpoint.
    pub endpoint: String,
    /// Payout address.
    pub payout: String,
    /// Worker threads.
    pub threads: usize,
    /// Attempts per thread between two template checks.
    pub batch: usize,
    /// Stop after publishing this many blocks.
    pub blocks: Option<u64>,
    /// Package cache directory.
    pub cache: PathBuf,
    /// Package sources (CDN or mirror URLs).
    pub sources: Vec<String>,
    /// Local table packages.
    pub local_packages: Vec<PathBuf>,
    /// Release public key packages must be signed with.
    pub release_key: Option<[u8; 32]>,
    /// Whether built-in reference engines may mine.
    pub builtin: bool,
    /// The graphics cards to mine on (0-based CUDA indices) with the package's CUDA engine; the CPU engine is the fallback when the package
    /// has none, there is no driver, or the startup self-test of a device fails. Empty mines on the CPU only.
    pub gpus: Vec<u32>,
    /// With `gpus`: mine on the cards only. A table whose package has no usable CUDA engine for this host is then not mined at all (its
    /// blocks are left to other miners) instead of falling back to the CPU, and the CPU never mines. Ignored without `gpus`.
    pub gpu_only: bool,
    /// With `gpus` and without `gpu_only`: the CPU and the cards mine at the same time. Otherwise each table is mined by what measures
    /// fastest on this computer: the CPU, the cards, or both.
    pub simultaneous: bool,
    /// Pool address. When set the miner works for that pool: it refuses any template that does not pay exactly this address, sends the
    /// header `x-swanomaly-worker: <payout>` on every call, and sends pool shares through `Pool.SubmitPoolShare`. `payout` is then the address
    /// the pool pays the miner's part to. `None` mines solo: the template must pay `payout`.
    pub pool: Option<String>,
}

/// The indices of the NVIDIA cards the driver reports (`nvidia-smi`); empty without the driver.
#[must_use]
pub fn nvidia_cards() -> Vec<u32> {
    let mut command = std::process::Command::new("nvidia-smi");
    command.args(["--query-gpu=index", "--format=csv,noheader"]).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    match command.output() {
        Ok(o) if o.status.success() => parse_cards(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// One index a line, as `nvidia-smi --query-gpu=index --format=csv,noheader` writes them.
fn parse_cards(listing: &str) -> Vec<u32> {
    listing.lines().filter_map(|l| l.trim().parse().ok()).collect()
}

/// What a miner on several cards, or on a card other than the first, is told when it starts.
fn warn_about_cards(gpus: &[u32]) {
    if gpus.len() > 1 {
        tracing::warn!(cards = gpus.len(), "mining on several graphics cards is experimental");
    }
    let by_slot = std::env::var("CUDA_DEVICE_ORDER").is_ok_and(|order| order == "PCI_BUS_ID");
    if !by_slot && (gpus.len() > 1 || gpus.iter().any(|&card| card > 0)) {
        tracing::warn!(
            "card numbers may differ between the CUDA driver and nvidia-smi: set CUDA_DEVICE_ORDER=PCI_BUS_ID before starting the miner"
        );
    }
}

/// A device that mines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Device {
    Cpu,
    /// CUDA index of a card.
    Gpu(u32),
}

impl std::fmt::Display for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Device::Cpu => f.write_str("cpu"),
            Device::Gpu(i) => write!(f, "gpu{i}"),
        }
    }
}

/// The counters of each device: the CPU and every card asked for.
struct Meters(BTreeMap<Device, Arc<Stats>>);

impl Meters {
    fn new(gpus: &[u32]) -> Meters {
        let devices = std::iter::once(Device::Cpu).chain(gpus.iter().map(|&i| Device::Gpu(i)));
        Meters(devices.map(|d| (d, Arc::default())).collect())
    }

    fn of(&self, device: Device) -> Arc<Stats> {
        self.0.get(&device).map_or_else(Arc::default, Arc::clone)
    }

    fn total(&self, count: impl Fn(&Stats) -> &std::sync::atomic::AtomicU64) -> u64 {
        self.0.values().map(|s| count(s).load(Ordering::Relaxed)).sum()
    }
}

/// The package cache in the platform's data directory.
#[must_use]
pub fn default_cache() -> PathBuf {
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from);
    if let Some(d) = var("XDG_DATA_HOME") {
        return d.join("swanomaly").join("packages");
    }
    if cfg!(windows)
        && let Some(d) = var("LOCALAPPDATA")
    {
        return d.join("Swanomaly").join("packages");
    }
    match var("HOME") {
        Some(h) if cfg!(target_os = "macos") => h.join("Library/Application Support/Swanomaly/packages"),
        Some(h) => h.join(".local/share/swanomaly/packages"),
        None => PathBuf::from("swanomaly-packages"),
    }
}

/// Name of the header that tells a pool which payout address a worker is.
pub const WORKER_HEADER: &str = "x-swanomaly-worker";

/// Adds `x-swanomaly-worker: <payout>` to every call when the miner works for a pool.
#[derive(Clone)]
pub struct WorkerHeader(Option<MetadataValue<tonic::metadata::Ascii>>);

impl Interceptor for WorkerHeader {
    fn call(&mut self, mut request: tonic::Request<()>) -> Result<tonic::Request<()>, tonic::Status> {
        if let Some(value) = &self.0 {
            request.metadata_mut().insert(WORKER_HEADER, value.clone());
        }
        Ok(request)
    }
}

type Wire = InterceptedService<Channel, WorkerHeader>;
type NodeConn = NodeClient<Wire>;
type PoolConn = PoolClient<Wire>;

/// A template was refused because it does not pay the address this miner works for.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct TemplateRefused(String);

/// The safety rule of a pool miner (and of a solo miner): the template must pay exactly the expected address. Solo, that is `payout`: a
/// node that answers with a template for another address would make the rig work for someone else. For a pool it is the pool address:
/// the miner takes nothing else from the pool than templates that pay the pool, whose accounting it can then check against the chain.
///
/// # Errors
/// [`TemplateRefused`] with a plain explanation when the template pays another address, or when `expected` is not an address of `network`.
pub fn check_template_pays(
    template_miner: &Address,
    network: Network,
    expected: &str,
    pool: bool,
) -> Result<(), TemplateRefused> {
    let wanted = Address::decode(expected, network)
        .map_err(|e| TemplateRefused(format!("{expected} is not an address of this network: {e}")))?;
    if *template_miner == wanted {
        return Ok(());
    }
    let got = template_miner.encode(network).unwrap_or_else(|_| hex::encode(template_miner.0));
    Err(TemplateRefused(if pool {
        format!(
            "refusing the template: it pays {got}, not the pool address {expected}; the miner never works for any other address"
        )
    } else {
        format!(
            "refusing the template: it pays {got}, not your payout address {expected}; the blocks and shares would go to someone else (use --pool <address> only if you mine for a pool)"
        )
    }))
}

/// Checks the payout address or the pool address the miner was given: an address of the node's network, of either version (0x00 Ed25519
/// or 0x01 hybrid, ADR 0134; a hybrid payout address is the recommended one, ADR 0144 D4).
///
/// # Errors
/// The text is not an address of `network` (wrong prefix, bad checksum, wrong length or an unknown version).
pub fn check_address(text: &str, network: Network, network_name: &str, what: &str) -> anyhow::Result<Address> {
    Address::decode(text, network).with_context(|| format!("{what} is not a {network_name} address"))
}

/// The tonic connections of a miner: the interceptor adds the worker header in pool mode.
fn connections(channel: Channel, worker: Option<&str>) -> anyhow::Result<(NodeConn, PoolConn)> {
    let header = worker
        .map(|w| {
            w.parse::<MetadataValue<tonic::metadata::Ascii>>()
                .with_context(|| "the payout address is not valid header text")
        })
        .transpose()?;
    let wire = InterceptedService::new(channel, WorkerHeader(header));
    Ok((NodeClient::new(wire.clone()), PoolClient::new(wire)))
}

/// The work of one template of the stream. `held` keeps the body between templates: the node sends only what changed (§12.2).
fn work_from(reply: &pb::TemplateReply, held: &mut Held) -> anyhow::Result<Work> {
    let template: Template = borsh::from_slice(&reply.template).context("template does not decode")?;
    let template_hash = template.hash()?;
    ensure!(reply.template_hash == template_hash, "template hash does not match the template");
    let (transactions, share_payouts) = held.body(reply, &template)?;
    Ok(Work { template, template_hash, transactions, share_payouts })
}

/// A winning attempt and the work it won, ready for the node.
struct Found {
    work: Arc<Work>,
    winning: Winning,
}

/// The workers on one template.
struct Job {
    template_hash: Hash,
    stop: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        // Workers leave at the next attempt boundary (§12.3 step 5).
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The engine a table is mined with.
#[derive(Clone)]
enum Choice {
    /// Built-in reference engine, one instance per worker thread.
    BuiltIn,
    /// Engine library from a verified package; one worker, the library uses every core itself.
    Native(Arc<Mutex<NativeEngine>>),
    /// The CUDA engine of a verified package on one GPU; one worker, with the attempts per batch sized for about a third of a second of device time,
    /// and the CUDA index of the card.
    Gpu(Arc<Mutex<NativeEngine>>, usize, u32),
}

impl Choice {
    fn device(&self) -> Device {
        match self {
            Choice::Gpu(_, _, card) => Device::Gpu(*card),
            Choice::BuiltIn | Choice::Native(_) => Device::Cpu,
        }
    }
}

/// The engines that mine a table at the same time: one, or the CPU and the cards.
type Plan = Vec<Choice>;

/// Wait before the same work is searched again after the node refused its block.
const REFUSED_BLOCK_PAUSE: Duration = Duration::from_secs(1);

impl Job {
    /// Its workers were told to stop: a block was found, or the engine failed.
    fn ended(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Where workers hand over winning attempts: blocks, and the shares that every node replays.
#[derive(Clone)]
struct Sinks {
    blocks: UnboundedSender<Found>,
    shares: UnboundedSender<Found>,
    /// The CUDA index of a card whose engine failed while mining.
    lost: UnboundedSender<u32>,
}

/// One worker: search, then hand over a winning attempt or a share the moment it is found (§12.3 steps 2-4).
fn run_worker(
    work: &Arc<Work>,
    engine: &mut dyn Engine,
    batch: usize,
    stop: &AtomicBool,
    stats: &Stats,
    sinks: &Sinks,
    pool_bits: Option<u32>,
) -> bool {
    let on_hit = |hit: ShareHit| {
        // The receiver is gone only when the miner is shutting down.
        let _ = sinks.shares.send(Found { work: Arc::clone(work), winning: hit.winning });
    };
    let searched = match pool_bits {
        Some(bits) => search_with_pool_shares(work, engine, batch, stop, stats, bits, &on_hit),
        None => search_with_shares(
            work,
            engine,
            batch,
            stop,
            stats,
            Some(&|w| on_hit(ShareHit { winning: w, network: true })),
        ),
    };
    match searched {
        Ok(Some(winning)) => {
            stop.store(true, Ordering::Relaxed);
            let _ = sinks.blocks.send(Found { work: Arc::clone(work), winning });
        }
        Ok(None) => {}
        Err(e) => {
            // Only this worker stops: the other devices of the job keep mining.
            tracing::error!(error = %e, "engine failed");
            return true;
        }
    }
    false
}

fn start_job(
    work: Work,
    plan: &[Choice],
    threads: usize,
    batch: usize,
    meters: &Meters,
    sinks: &Sinks,
    pool_bits: Option<u32>,
) -> Result<Job, MinerError> {
    let work = Arc::new(work);
    let stop = Arc::new(AtomicBool::new(false));
    let spawn = |name: String, body: Box<dyn FnOnce() + Send>| {
        if let Err(e) = std::thread::Builder::new().name(name).spawn(body) {
            tracing::error!(error = %e, "cannot start a worker thread");
        }
    };
    for choice in plan {
        let stats = &meters.of(choice.device());
        match choice {
            Choice::BuiltIn => {
                let engines = (0..threads)
                    .map(|_| engine_for(work.template.table_id, work.template.table_version))
                    .collect::<Result<Vec<_>, _>>()?;
                for (i, mut engine) in engines.into_iter().enumerate() {
                    let (work, stop, stats, sinks) =
                        (Arc::clone(&work), Arc::clone(&stop), Arc::clone(stats), sinks.clone());
                    spawn(
                        format!("swanomaly-worker-{i}"),
                        Box::new(move || {
                            run_worker(&work, engine.as_mut(), batch, &stop, &stats, &sinks, pool_bits);
                        }),
                    );
                }
            }
            Choice::Gpu(engine, gpu_batch, card) => {
                let (engine, work, stop, stats, sinks, gpu_batch) = (
                    Arc::clone(engine),
                    Arc::clone(&work),
                    Arc::clone(&stop),
                    Arc::clone(stats),
                    sinks.clone(),
                    *gpu_batch,
                );
                let card = *card;
                spawn(
                    format!("swanomaly-gpu-{card}"),
                    Box::new(move || {
                        if let Ok(mut guard) = engine.lock()
                            && run_worker(&work, &mut *guard, gpu_batch, &stop, &stats, &sinks, pool_bits)
                        {
                            // The receiver is gone only when the miner is shutting down.
                            let _ = sinks.lost.send(card);
                        }
                    }),
                );
            }
            Choice::Native(engine) => {
                let (engine, work, stop, stats, sinks) =
                    (Arc::clone(engine), Arc::clone(&work), Arc::clone(&stop), Arc::clone(stats), sinks.clone());
                spawn(
                    "swanomaly-native".into(),
                    Box::new(move || {
                        // The previous job's worker releases the engine at its next batch boundary.
                        if let Ok(mut guard) = engine.lock() {
                            run_worker(
                                &work,
                                &mut *guard,
                                batch * threads * NATIVE_BATCH_FACTOR,
                                &stop,
                                &stats,
                                &sinks,
                                pool_bits,
                            );
                        }
                    }),
                );
            }
        }
    }
    Ok(Job { template_hash: work.template_hash, stop })
}

/// Runs the first golden vectors of the table through an engine. An engine mines only after it reproduced them (§12.4): a table whose
/// vectors this miner does not carry is not mined (the package signature proves who built the engine, not that it reproduces the
/// reference on this processor), and the log says so.
fn golden_check(engine: &mut dyn Engine, key: (u32, u32)) -> anyhow::Result<bool> {
    if golden_vectors(key.0, key.1).is_err() {
        tracing::error!(
            table = key.0,
            version = key.1,
            "this miner carries no golden vectors for the table, so its engine cannot be checked; not mining this table (update the miner)"
        );
        return Ok(false);
    }
    let (ok, n) = self_test(engine, STARTUP_GOLDEN)?;
    if n > 0 && ok == n {
        tracing::info!(table = key.0, version = key.1, vectors = n, "engine matches its golden vectors");
    } else {
        tracing::error!(
            table = key.0,
            version = key.1,
            ok,
            n,
            "engine fails its golden vectors; not mining this table"
        );
    }
    Ok(n > 0 && ok == n)
}

/// Device time of one GPU batch. A card needs tens of thousands of attempts in flight to be efficient, so its batches are longer than a CPU batch; this still ends within the 2 s of §12.9.
const GPU_BATCH_MILLIS: u128 = 1_200;

/// How an engine rate is probed: batches grow by a factor of four from `start` attempts up to `max`; a batch of at least `enough` attempts that takes 0.4 s ends the probe, and so
/// does the probe as a whole once it has run for 12 s. A card measured on a few hundred attempts looks much slower than it is, because it needs tens of thousands in flight, hence
/// `enough` = 8,192 for a GPU. A table whose attempts are long on a card (ATM-03: about 4 s for one attempt) takes as long for 256 attempts as for 4,096, so a slow small batch
/// must not end the probe: it would report 61 attempts per second for a card that does 2,400 and the miner would pick the processor.
#[derive(Clone, Copy)]
struct Probe {
    start: usize,
    enough: usize,
    max: usize,
}

/// Longest a rate probe runs, all its batches together.
const PROBE_BUDGET_MICROS: u128 = 12_000_000;

/// Whether a probe stops after a batch of `n` attempts that took `micros`, `total_micros` into the probe.
fn probe_done(probe: Probe, n: usize, micros: u128, total_micros: u128) -> bool {
    n >= probe.max || (n >= probe.enough && micros >= 400_000) || total_micros >= PROBE_BUDGET_MICROS
}

/// Attempts per second of an engine on fixed seeds that are never mined (the largest batch of the probe gives the rate).
fn engine_rate(engine: &mut NativeEngine, probe: Probe, rarity_bits: i64) -> anyhow::Result<u128> {
    let mut n = probe.start.max(1);
    let mut round = 0u64;
    let mut total_micros = 0u128;
    loop {
        round += 1;
        let mut seeds = vec![[0u8; 32]; n];
        for (i, s) in seeds.iter_mut().enumerate() {
            s[..8].copy_from_slice(&((round << 40) + i as u64).to_le_bytes());
            s[8..16].copy_from_slice(b"rate-run");
        }
        let mut out = vec![swanomaly_tsf::EngineResult::default(); n];
        let began = Instant::now();
        engine.run_batch(&seeds, rarity_bits, &mut out)?;
        let micros = began.elapsed().as_micros().max(1);
        let rate = n as u128 * 1_000_000 / micros;
        total_micros += micros;
        if probe_done(probe, n, micros, total_micros) {
            return Ok(rate);
        }
        n = (n * 4).min(probe.max);
    }
}

/// Loads the CUDA engine of a package on GPU `device` (CUDA index, 0-based; the library's device index is one more), checks it against the golden vectors, and measures its
/// rate. Returns the choice with its batch (about 0.3 s of device time) and the rate. `Ok(None)` when the package has no CUDA engine for this host.
fn gpu_engine(
    packages: &Packages,
    package: &swanomaly_pkg::Package,
    key: (u32, u32),
    rarity_bits: i64,
    (slot, device): (usize, u32),
    threads: usize,
) -> anyhow::Result<Option<Choice>> {
    let Some((name, path)) = packages.engine_file(package, true)? else { return Ok(None) };
    let path = instance_of(&path, slot)?;
    let mut engine = NativeEngine::load(&path, key.0, key.1, device + 1, rarity_bits)?;
    // The cores that re-check every hit of the card stay within the thread setting (an older engine ignores it).
    engine.set_threads(threads);
    if !golden_check(&mut engine, key)? {
        anyhow::bail!("the GPU engine does not reproduce the golden vectors");
    }
    let rate = engine_rate(&mut engine, Probe { start: 256, enough: 8_192, max: 262_144 }, rarity_bits)?;
    let batch = usize::try_from(rate * GPU_BATCH_MILLIS / 1_000).unwrap_or(2_048).clamp(2_048, 1 << 20);
    tracing::info!(table = key.0, version = key.1, engine = %name, device, attempts_per_s = %rate, batch, "engine loaded from package on the GPU");
    Ok(Some(Choice::Gpu(Arc::new(Mutex::new(engine)), batch, device)))
}

/// The part of the settings that decides which engine a table is mined with.
#[derive(Clone)]
struct EngineSettings {
    builtin: bool,
    gpus: Vec<u32>,
    gpu_only: bool,
    simultaneous: bool,
    threads: usize,
    batch: usize,
}

impl EngineSettings {
    fn of(s: &Settings) -> EngineSettings {
        EngineSettings {
            builtin: s.builtin,
            gpus: s.gpus.clone(),
            gpu_only: s.gpu_only && !s.gpus.is_empty(),
            simultaneous: s.simultaneous && !s.gpus.is_empty(),
            threads: s.threads,
            batch: s.batch,
        }
    }
}

/// The engines of the cards asked for. A card whose engine fails is left out; `Err` when none is usable:
/// `None` when the package has no CUDA engine for this host.
fn card_engines(
    packages: &Packages,
    package: &swanomaly_pkg::Package,
    key: (u32, u32),
    rarity_bits: i64,
    es: &EngineSettings,
) -> Result<Plan, Option<anyhow::Error>> {
    let (mut cards, mut failure) = (Plan::new(), None);
    for (slot, &card) in es.gpus.iter().enumerate() {
        match gpu_engine(packages, package, key, rarity_bits, (slot, card), es.threads) {
            Ok(Some(choice)) => cards.push(choice),
            Ok(None) => return Err(None),
            Err(e) => {
                tracing::warn!(table = key.0, device = card, error = %e, "a graphics card is left out for this table");
                failure = Some(e);
            }
        }
    }
    if cards.is_empty() { Err(failure) } else { Ok(cards) }
}

/// How long each configuration of the automatic mode is measured.
const COMPARE_WINDOW: Duration = Duration::from_secs(6);

/// Attempts per second of engines that run at the same time, each with its mining batch (`native_batch` for the processor), over `window`.
fn rate_together(plan: &[Choice], native_batch: usize, rarity_bits: i64, window: Duration) -> anyhow::Result<u128> {
    std::thread::scope(|scope| {
        let running: Vec<_> = plan
            .iter()
            .filter_map(|choice| match choice {
                Choice::Native(engine) => Some((engine, native_batch.max(1))),
                Choice::Gpu(engine, batch, _) => Some((engine, *batch)),
                Choice::BuiltIn => None,
            })
            .map(|(engine, batch)| {
                scope.spawn(move || -> anyhow::Result<u128> {
                    let mut engine = engine.lock().map_err(|_| anyhow::anyhow!("engine lock poisoned"))?;
                    let mut seeds = vec![[0u8; 32]; batch];
                    let mut out = vec![swanomaly_tsf::EngineResult::default(); batch];
                    let (began, mut attempts) = (Instant::now(), 0u64);
                    while began.elapsed() < window {
                        for seed in &mut seeds {
                            attempts += 1;
                            seed[..8].copy_from_slice(&attempts.to_le_bytes());
                        }
                        engine.run_batch(&seeds, rarity_bits, &mut out)?;
                    }
                    Ok(u128::from(attempts) * 1_000_000 / began.elapsed().as_micros().max(1))
                })
            })
            .collect();
        running.into_iter().map(|r| r.join().map_err(|_| anyhow::anyhow!("a measuring thread failed"))?).sum()
    })
}

/// What the automatic mode mines with.
#[derive(Debug, PartialEq, Eq)]
enum Fastest {
    Cpu,
    Cards,
    Both,
}

/// The fastest of the three measures. Both at once must win by 5 %: below that the measure does not tell, and one side alone draws less power.
fn fastest(cpu: u128, cards: u128, both: u128) -> Fastest {
    if both * 100 > cpu.max(cards) * 105 {
        Fastest::Both
    } else if cpu >= cards {
        Fastest::Cpu
    } else {
        Fastest::Cards
    }
}

/// An engine library holds one device for each loaded instance, and a file is loaded once: each card after the first gets its own copy.
fn instance_of(path: &std::path::Path, slot: usize) -> anyhow::Result<PathBuf> {
    if slot == 0 {
        return Ok(path.to_path_buf());
    }
    let name = path.file_name().and_then(|n| n.to_str()).context("engine file name")?;
    let copy = path.with_file_name(format!("card{slot}-{name}"));
    let bytes = std::fs::read(path)?;
    if !std::fs::read(&copy).is_ok_and(|on_disk| on_disk == bytes) {
        packages::write_replacing(&copy, &bytes, true)?;
    }
    Ok(copy)
}

/// Picks the engines of a table: a verified package first, then the built-in reference engine.
fn plan_of(
    packages: &Packages,
    package_hash: Hash,
    key: (u32, u32),
    rarity_bits: i64,
    es: &EngineSettings,
) -> anyhow::Result<Option<Plan>> {
    let threads = es.threads;
    if let Some(package) = packages.resolve(key, package_hash)? {
        let mut cards: Option<Plan> = None;
        if !es.gpus.is_empty() {
            match card_engines(packages, &package, key, rarity_bits, es) {
                Ok(found) => cards = Some(found),
                Err(None) if es.gpu_only => {
                    tracing::warn!(
                        table = key.0,
                        "the package has no CUDA engine for this host and processor mining is turned off: this table is not mined"
                    );
                    return Ok(None);
                }
                Err(Some(e)) if es.gpu_only => {
                    tracing::warn!(table = key.0, error = %e, "the GPU engine is not usable and processor mining is turned off: this table is not mined");
                    return Ok(None);
                }
                Err(None) => {
                    tracing::warn!(table = key.0, "the package has no CUDA engine for this host; mining on the CPU");
                }
                Err(Some(e)) => {
                    tracing::warn!(table = key.0, error = %e, "the GPU engine is not usable; mining on the CPU");
                }
            }
        }
        if es.gpu_only {
            if cards.is_none() {
                tracing::warn!(
                    table = key.0,
                    "no graphics card is left and processor mining is turned off: this table is not mined"
                );
                return Ok(None);
            }
            tracing::info!(table = key.0, "mining on the GPU (processor mining is turned off)");
            return Ok(cards);
        }
        let Some((name, path)) = packages.engine_file(&package, false)? else {
            if let Some(cards) = cards {
                tracing::info!(table = key.0, "mining on the GPU");
                return Ok(Some(cards));
            }
            tracing::warn!(table = key.0, "the package has no engine for this host");
            return builtin_plan(key, es);
        };
        let mut cpu = NativeEngine::load(&path, key.0, key.1, 0, rarity_bits)?;
        // `--threads` caps the cores of the engine too, not only the size of its batches (an older engine ignores it).
        if !cpu.set_threads(threads) {
            tracing::warn!(table = key.0, "this engine library is older than the thread setting: it uses every core");
        }
        if cards.is_none() {
            tracing::info!(table = key.0, engine = %name, "engine loaded from package");
        }
        let cpu_ok = golden_check(&mut cpu, key)?;
        let cpu = Choice::Native(Arc::new(Mutex::new(cpu)));
        let Some(mut cards) = cards else { return Ok(cpu_ok.then(|| vec![cpu])) };
        if !cpu_ok {
            tracing::info!(table = key.0, "mining on the GPU");
            return Ok(Some(cards));
        }
        if es.simultaneous {
            tracing::info!(table = key.0, engine = %name, cards = cards.len(), "mining on the processor and the GPU at the same time");
            cards.insert(0, cpu);
            return Ok(Some(cards));
        }
        // Automatic: measured on this machine at the rarity of the block, never assumed: the processor alone, the cards alone, both at once
        // (both can give less than the cards alone: the processor also re-computes every hit of a card).
        let mut both = vec![cpu.clone()];
        both.extend(cards.iter().cloned());
        let native_batch = es.batch * threads * NATIVE_BATCH_FACTOR;
        let cpu_rate = rate_together(std::slice::from_ref(&cpu), native_batch, rarity_bits, COMPARE_WINDOW)?;
        // A card that fails here must not stop the miner: its configurations then count as nothing.
        let measure = |plan: &[Choice]| {
            rate_together(plan, native_batch, rarity_bits, COMPARE_WINDOW).unwrap_or_else(|e| {
                tracing::warn!(table = key.0, error = %e, "a graphics card failed while it was measured");
                0
            })
        };
        let cards_rate = measure(&cards);
        let both_rate = measure(&both);
        tracing::info!(table = key.0, engine = %name, cpu = %cpu_rate, gpu = %cards_rate, together = %both_rate, "attempts per second measured: processor, cards, both at once");
        return Ok(Some(match fastest(cpu_rate, cards_rate, both_rate) {
            Fastest::Both => {
                tracing::info!(table = key.0, engine = %name, cards = cards.len(), "mining on the processor and the GPU at the same time");
                both
            }
            Fastest::Cpu => {
                tracing::info!(
                    table = key.0,
                    "the CPU engine is faster than the GPU engine for this table; mining on the CPU"
                );
                vec![cpu]
            }
            Fastest::Cards => {
                tracing::info!(table = key.0, "mining on the GPU");
                cards
            }
        }));
    }
    builtin_plan(key, es)
}

/// The built-in reference engine on the CPU, when it may mine and passes its check.
fn builtin_plan(key: (u32, u32), es: &EngineSettings) -> anyhow::Result<Option<Plan>> {
    if !es.builtin || es.gpu_only {
        return Ok(None);
    }
    match engine_for(key.0, key.1) {
        Ok(mut engine) => Ok(golden_check(engine.as_mut(), key)?.then(|| vec![Choice::BuiltIn])),
        Err(MinerError::NoEngine(..)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

async fn choose_engine(
    node: &mut NodeConn,
    packages: &Arc<Packages>,
    key: (u32, u32),
    rarity_bits: i64,
    es: EngineSettings,
) -> anyhow::Result<Option<Plan>> {
    // A node's public rate limit (§6.19) slows a miner down; it never stops it.
    let mut waits = 0u32;
    let registry = loop {
        match node.get_table_registry(pb::Empty {}).await {
            Err(s) if s.code() == tonic::Code::ResourceExhausted && waits < 600 => {
                waits += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            other => break other?.into_inner(),
        }
    };
    let package_hash: Hash = registry
        .tables
        .iter()
        .find(|t| (t.table_id, t.version) == key)
        .and_then(|t| t.package_hash.as_slice().try_into().ok())
        .unwrap_or([0; 32]);
    let packages = Arc::clone(packages);
    tokio::task::spawn_blocking(move || plan_of(&packages, package_hash, key, rarity_bits, &es)).await?
}

/// How a share goes out: to the node when the miner works alone (the chain pays it), or to the pool, which counts it and forwards the ones
/// the chain pays.
#[derive(Clone)]
enum ShareRoute {
    Node(NodeConn),
    Pool(PoolConn),
}

/// Statuses with which a node or a pool says it counted a share.
fn share_counted(status: &str) -> bool {
    matches!(status, "kept" | "pool_share")
}

/// Whether the `count`-th refused share is written to the log: the first one, then every hundredth, so that an engine that produces
/// shares nobody accepts is seen at warn level without a flood (at most 20 shares leave the miner in a second).
fn log_refusal(count: u64) -> bool {
    count == 1 || count.is_multiple_of(100)
}

/// Pauses before each new try of a share turned away for now. Short: a share counts only while its round is open.
const SHARE_RETRY_DELAYS_MS: [u64; 2] = [1_000, 3_000];

/// Most shares waiting to be sent again at once, so that the new tries stay far under the node's limit per address.
const MAX_SHARES_WAITING: u64 = 8;

/// What became of the shares a node or a pool turned away without checking them (checklist line B8): the measure of honest work
/// refused. `total` counts shares, not answers; each ends in `recovered`, in `lost`, or in the answer of a new try.
#[derive(Debug, Default)]
struct TurnedAway {
    total: std::sync::atomic::AtomicU64,
    /// Kept after a new try.
    recovered: std::sync::atomic::AtomicU64,
    /// Never checked: still turned away after the last try, or too many were waiting.
    lost: std::sync::atomic::AtomicU64,
    waiting: std::sync::atomic::AtomicU64,
}

/// Whether a share was turned away before it was checked, so that the same share may be sent again: the limit of calls, or a busy or
/// restarting node or pool. An address slowed for its refused shares is not: it is to send less.
fn turned_away_for_now(status: &tonic::Status) -> bool {
    passing_refusal(status.code()) && !status.message().starts_with("too many refused shares")
}

/// Sends a share, again after each of `delays` while it is turned away for now, and counts what became of it in `away`.
async fn submit_counting<T, F, Fut>(delays: &[Duration], away: &TurnedAway, mut attempt: F) -> Result<T, tonic::Status>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, tonic::Status>>,
{
    let first = attempt().await;
    let Err(status) = &first else { return first };
    if !turned_away_for_now(status) {
        return first;
    }
    away.total.fetch_add(1, Ordering::Relaxed);
    if away.waiting.fetch_add(1, Ordering::Relaxed) >= MAX_SHARES_WAITING {
        away.waiting.fetch_sub(1, Ordering::Relaxed);
        away.lost.fetch_add(1, Ordering::Relaxed);
        return first;
    }
    let mut last = first;
    for delay in delays {
        tokio::time::sleep(*delay).await;
        last = attempt().await;
        if !matches!(&last, Err(s) if turned_away_for_now(s)) {
            break;
        }
    }
    away.waiting.fetch_sub(1, Ordering::Relaxed);
    if matches!(&last, Err(s) if turned_away_for_now(s)) {
        away.lost.fetch_add(1, Ordering::Relaxed);
    }
    last
}

/// Sends a share in the background and counts it once the node (or the pool) has replayed and kept it. A share turned away for now is
/// sent again. A share the node or the pool refuses is counted and logged at warn level (review 2026-12-19, L-5): a refusal is the
/// only sign of an engine that diverges.
fn send_share(
    route: &ShareRoute,
    share: &Found,
    verified: &Arc<std::sync::atomic::AtomicU64>,
    refused: &Arc<std::sync::atomic::AtomicU64>,
    away: &Arc<TurnedAway>,
) {
    let Ok(raw) = encode(&share_of(&share.work, &share.winning)) else { return };
    let (route, verified, refused, away) = (route.clone(), Arc::clone(verified), Arc::clone(refused), Arc::clone(away));
    tokio::spawn(async move {
        let delays = SHARE_RETRY_DELAYS_MS.map(Duration::from_millis);
        let mut tries = 0u32;
        let reply = submit_counting(&delays, &away, || {
            tries += 1;
            let (route, raw) = (route.clone(), raw.clone());
            async move {
                match route {
                    ShareRoute::Node(mut node) => node.submit_share(pb::RawRequest { raw }).await,
                    ShareRoute::Pool(mut pool) => pool.submit_pool_share(pb::RawRequest { raw }).await,
                }
            }
        })
        .await;
        match reply {
            Ok(r) if share_counted(&r.get_ref().status) => {
                verified.fetch_add(1, Ordering::Relaxed);
                if tries > 1 {
                    away.recovered.fetch_add(1, Ordering::Relaxed);
                }
            }
            // Stale, already known and round-full shares are normal at a template switch: info, not a fault.
            Ok(r) => tracing::info!(status = %r.get_ref().status, "share not kept"),
            // Never checked, so not a refusal of the work: counted in `away`.
            Err(e) if turned_away_for_now(&e) => tracing::info!(error = %e.message(), "share turned away and given up"),
            Err(e) => {
                let count = refused.fetch_add(1, Ordering::Relaxed) + 1;
                if log_refusal(count) {
                    tracing::warn!(
                        error = %e.message(),
                        code = ?e.code(),
                        refused_shares = count,
                        "share refused by the node or the pool (an engine that does not reproduce the reference would show here)"
                    );
                }
            }
        }
    });
}

/// Pauses before each new try of a block the node refused for a passing reason (about 16 s in all, well inside a 120 s block time).
const BLOCK_RETRY_DELAYS_MS: [u64; 6] = [250, 500, 1_000, 2_000, 4_000, 8_000];

/// Most shares the miner sends in a second. The node rate-limits each address (the default allows 50 calls a second after a burst of
/// 200), and the same limit covers the winning block: a miner that floods the node with shares can see its own block refused. A round
/// pays at most 128 shares (§6.12), so a share dropped here costs next to nothing.
const MAX_SHARES_PER_SECOND: u64 = 20;

/// Whether a refusal is the kind that can pass: the limit of the node, a busy or restarting node.
fn passing_refusal(code: tonic::Code) -> bool {
    matches!(
        code,
        tonic::Code::ResourceExhausted
            | tonic::Code::Unavailable
            | tonic::Code::DeadlineExceeded
            | tonic::Code::Aborted
    )
}

/// Runs `attempt` again, after each of `delays`, while the node refuses for a passing reason; any other answer ends it.
async fn retry_passing<T, F, Fut>(delays: &[Duration], mut attempt: F) -> Result<T, tonic::Status>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, tonic::Status>>,
{
    let mut tries = 0;
    loop {
        match attempt().await {
            Err(status) if passing_refusal(status.code()) && tries < delays.len() => {
                tracing::warn!(error = %status.message(), try_again_in_ms = delays[tries].as_millis(), "block refused for now; trying again");
                tokio::time::sleep(delays[tries]).await;
                tries += 1;
            }
            other => return other,
        }
    }
}

/// A token bucket that keeps the shares sent to the node (or the pool) under [`MAX_SHARES_PER_SECOND`].
struct ShareLimiter {
    /// Thousandths of a share.
    tokens: u64,
    last: Instant,
    dropped: u64,
}

impl ShareLimiter {
    fn new(now: Instant) -> ShareLimiter {
        ShareLimiter { tokens: MAX_SHARES_PER_SECOND * 1_000, last: now, dropped: 0 }
    }

    /// Whether one more share may go out at `now`; counts the ones that may not.
    fn allow(&mut self, now: Instant) -> bool {
        let elapsed_ms = u64::try_from(now.saturating_duration_since(self.last).as_millis()).unwrap_or(u64::MAX);
        self.last = now;
        self.tokens = self
            .tokens
            .saturating_add(elapsed_ms.saturating_mul(MAX_SHARES_PER_SECOND))
            .min(MAX_SHARES_PER_SECOND * 1_000);
        if self.tokens >= 1_000 {
            self.tokens -= 1_000;
            true
        } else {
            self.dropped += 1;
            false
        }
    }
}

/// Sends a share unless the rate cap says the node has had enough of them.
fn offer_share(
    limiter: &mut ShareLimiter,
    route: &ShareRoute,
    share: &Found,
    verified: &Arc<std::sync::atomic::AtomicU64>,
    refused: &Arc<std::sync::atomic::AtomicU64>,
    away: &Arc<TurnedAway>,
) {
    if limiter.allow(Instant::now()) {
        send_share(route, share, verified, refused, away);
    } else if limiter.dropped % 1_000 == 1 {
        tracing::debug!(dropped = limiter.dropped, "share rate cap reached; extra shares are not sent");
    }
}

/// Publishes a block from its own task, so the loop keeps working while it waits to try again; the answer goes to `done`.
fn spawn_publish(node: &NodeConn, done: &UnboundedSender<anyhow::Result<(u64, Hash, String)>>, found: Found) {
    let (node, done) = (node.clone(), done.clone());
    tokio::spawn(async move {
        let _ = done.send(publish(node, found).await);
    });
}

/// Publishes the block of a winning attempt, trying again while the node only refuses for now; returns the submit status.
async fn publish(node: NodeConn, found: Found) -> anyhow::Result<(u64, Hash, String)> {
    let block = assemble(&found.work, &found.winning);
    let raw = encode(&block)?;
    let delays = BLOCK_RETRY_DELAYS_MS.map(Duration::from_millis);
    let reply = retry_passing(&delays, || {
        let (mut node, raw) = (node.clone(), raw.clone());
        async move { node.submit_block(pb::RawRequest { raw }).await }
    })
    .await
    .map_err(|s| anyhow::anyhow!("node refused the block: {}", s.message()))?
    .into_inner();
    let hash: Hash = reply.hash.as_slice().try_into().context("block hash must be 32 bytes")?;
    Ok((found.work.template.height, hash, reply.status))
}

/// The rate of one device (`cpu`, or `gpu<CUDA index>`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct DeviceRate {
    /// `cpu`, `gpu0`, `gpu1`…
    pub device: String,
    /// Attempts per second.
    pub attempts_per_second: u64,
}

/// What a running miner reports (desktop app, §17.3). Outcomes are never part of it (§12.5).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct MinerStatus {
    /// Whether the loop is running.
    pub running: bool,
    /// Network name once connected.
    pub network: Option<String>,
    /// Payout address in use.
    pub payout: Option<String>,
    /// Pool address the miner works for, when it mines for a pool.
    pub pool: Option<String>,
    /// Height of the current work.
    pub height: Option<u64>,
    /// Table id and version of the current work.
    pub table: Option<(u32, u32)>,
    /// Difficulty bits of the current work.
    pub difficulty_bits: Option<i64>,
    /// Whether an engine mines the current table (false: left to other miners, or its engine is still loading).
    pub mining_table: bool,
    /// The engine of the current table is being fetched and checked: nothing is known yet about mining it.
    pub loading_engine: bool,
    /// Attempts per second over the last second, all devices together.
    pub attempts_per_second: u64,
    /// The same for each device that mines the current table.
    pub device_rates: Vec<DeviceRate>,
    /// Attempts since start.
    pub attempts: u64,
    /// Shares found since start.
    pub shares: u64,
    /// Shares the node replayed and kept.
    pub shares_verified: u64,
    /// Blocks published since start.
    pub blocks: u64,
    /// Unix time of the last block this miner published.
    pub last_block_unix: Option<u64>,
    /// Height of the last block this miner published.
    pub last_block_height: Option<u64>,
    /// Hash (hex) of the last block this miner published, for its seal.
    pub last_block_hash: Option<String>,
    /// Table of the last block this miner published, for its seal.
    pub last_block_table: Option<u32>,
    /// Why the loop stopped, when it failed.
    pub error: Option<String>,
}

impl MinerStatus {
    /// The status as a new connection starts, or while a lost one is waited for: the miner is on and the figures of the run so far stay
    /// (attempts, shares, blocks, the last block); what belonged to the connection is cleared. A run starts from the default status.
    #[must_use]
    pub fn between_connections(&self) -> MinerStatus {
        MinerStatus {
            running: true,
            attempts: self.attempts,
            shares: self.shares,
            shares_verified: self.shares_verified,
            blocks: self.blocks,
            last_block_unix: self.last_block_unix,
            last_block_height: self.last_block_height,
            last_block_hash: self.last_block_hash.clone(),
            last_block_table: self.last_block_table,
            ..MinerStatus::default()
        }
    }
}

/// Shared status of a running miner.
pub type StatusCell = Arc<Mutex<MinerStatus>>;

/// Shortest span a rate is measured over.
const RATE_SPAN: Duration = Duration::from_secs(5);
/// Without a finished batch for this long, the rate shown is zero.
const RATE_STALL: Duration = Duration::from_secs(120);

/// Attempts per second over the batches that finished, not over the last second: attempts are counted when a batch ends, and a batch
/// of a slow table can take more than ten seconds. For display only.
struct RateMeter {
    table: Option<(u32, u32)>,
    /// When the count moved; the oldest mark is where the measured span begins. Never empty.
    marks: VecDeque<(Instant, u64)>,
    rate: u64,
}

impl RateMeter {
    fn new(now: Instant) -> Self {
        Self { table: None, marks: VecDeque::from([(now, 0)]), rate: 0 }
    }

    /// `table` is the table being mined, `None` when none is. Zero until a batch of it has finished.
    fn rate(&mut self, now: Instant, attempts: u64, table: Option<(u32, u32)>) -> u64 {
        let last = self.marks.back().copied().unwrap_or((now, attempts));
        if table != self.table || table.is_none() {
            // Rates of two tables do not compare: the span starts again.
            self.table = table;
            self.marks = VecDeque::from([(now, attempts)]);
            self.rate = 0;
        } else if attempts > last.1 {
            self.marks.push_back((now, attempts));
            while self.marks.len() > 2 && now.saturating_duration_since(self.marks[1].0) >= RATE_SPAN {
                self.marks.pop_front();
            }
            let (from, base) = self.marks[0];
            let millis = now.saturating_duration_since(from).as_millis().max(1);
            self.rate = u64::try_from(u128::from(attempts - base) * 1000 / millis).unwrap_or(u64::MAX);
        } else if now.saturating_duration_since(last.0) >= RATE_STALL {
            self.rate = 0;
        }
        self.rate
    }
}

/// Figures for the status every second and for the log every ten.
struct Reporter {
    ticks: u64,
    last_attempts: u64,
    last_shares: u64,
    last_verified: u64,
    /// One per device that has mined.
    meters: BTreeMap<String, RateMeter>,
}

impl Reporter {
    fn new() -> Self {
        Self { ticks: 0, last_attempts: 0, last_shares: 0, last_verified: 0, meters: BTreeMap::new() }
    }

    fn tick(
        &mut self,
        devices: &Meters,
        shares_verified: &std::sync::atomic::AtomicU64,
        shares_refused: &std::sync::atomic::AtomicU64,
        away: &TurnedAway,
        blocks: u64,
        cell: &StatusCell,
    ) {
        let attempts = devices.total(|s| &s.attempts);
        let done = attempts - self.last_attempts;
        self.last_attempts = attempts;
        let table = cell.lock().ok().and_then(|st| if st.mining_table { st.table } else { None });
        let mining = cell.lock().map_or_default(|st| st.device_rates.clone());
        let now = Instant::now();
        let mut rates = BTreeMap::new();
        for (device, stats) in &devices.0 {
            let name = device.to_string();
            // A device that does not mine this table has no rate: its span starts again when it does.
            let table = table.filter(|_| mining.iter().any(|r| r.device == name));
            let meter = self.meters.entry(name.clone()).or_insert_with(|| RateMeter::new(now));
            let rate = meter.rate(now, stats.attempts.load(Ordering::Relaxed), table);
            rates.insert(name, rate);
        }
        let per_s: u64 = rates.values().sum();
        let by_device = mining
            .iter()
            .map(|r| format!("{}:{}", r.device, rates.get(&r.device).copied().unwrap_or(0)))
            .collect::<Vec<_>>()
            .join(",");
        let shares = devices.total(|s| &s.shares);
        let verified = shares_verified.load(Ordering::Relaxed);
        // Added, not set: the status counts the whole run, over every connection.
        let (found, kept) = (shares - self.last_shares, verified - self.last_verified);
        (self.last_shares, self.last_verified) = (shares, verified);
        update(cell, |st| {
            st.attempts_per_second = per_s;
            st.attempts += done;
            st.shares += found;
            st.shares_verified += kept;
            for r in &mut st.device_rates {
                r.attempts_per_second = rates.get(&r.device).copied().unwrap_or(0);
            }
        });
        self.ticks += 1;
        if self.ticks.is_multiple_of(10) {
            let refused = shares_refused.load(Ordering::Relaxed);
            tracing::info!(
                attempts_per_s = per_s,
                attempts,
                shares,
                shares_verified = verified,
                shares_refused = refused,
                shares_turned_away = away.total.load(Ordering::Relaxed),
                shares_recovered = away.recovered.load(Ordering::Relaxed),
                shares_lost = away.lost.load(Ordering::Relaxed),
                blocks,
                devices = %by_device,
                "stats"
            );
        }
    }
}

/// Records a published block in the status, for the desktop app's seal stamp (ADR 0046).
fn record_block(cell: &StatusCell, height: u64, hash: &Hash) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    update(cell, |st| {
        st.blocks += 1;
        st.last_block_unix = Some(now);
        st.last_block_height = Some(height);
        st.last_block_hash = Some(hex::encode(hash));
        st.last_block_table = st.table.map(|t| t.0);
    });
}

fn update(status: &StatusCell, f: impl FnOnce(&mut MinerStatus)) {
    if let Ok(mut s) = status.lock() {
        f(&mut s);
    }
}

/// Mines until `shutdown` completes, the node closes the work stream, or `s.blocks` blocks are
/// published; `status` follows the loop.
///
/// # Errors
/// Connection, protocol or engine failures.
pub async fn mine(
    s: Settings,
    shutdown: impl std::future::Future<Output = ()>,
    status: StatusCell,
) -> anyhow::Result<()> {
    update(&status, |st| *st = st.between_connections());
    let result = Box::pin(mine_inner(s, shutdown, &status)).await;
    update(&status, |st| {
        st.running = false;
        st.attempts_per_second = 0;
        st.device_rates.clear();
        st.loading_engine = false;
        st.error = result.as_ref().err().map(|e| format!("{e:#}"));
    });
    result
}

/// Asks the pool for its terms, checks that it is the pool the miner was set up for, and returns its `pool_share_bits`. The terms are the
/// pool's statement; the chain shows what the pool is actually paid, and the template rule is what keeps the rig working for the pool only.
async fn pool_terms(
    client: &mut PoolConn,
    pool: &str,
    network: Network,
    network_name: &str,
    endpoint: &str,
) -> anyhow::Result<u32> {
    check_address(pool, network, network_name, "pool address")?;
    let terms = client
        .get_pool_info(pb::Empty {})
        .await
        .map_err(|e| anyhow::anyhow!("--pool is set but {endpoint} does not answer as a pool: {}", e.message()))?
        .into_inner();
    ensure!(
        terms.pool_address == pool,
        "the pool at {endpoint} pays {}, not {pool}; refusing to work for it",
        terms.pool_address
    );
    ensure!(terms.pool_share_bits <= MAX_POOL_SHARE_BITS, "the pool asks for more share bits than the maximum");
    tracing::info!(
        pool = %pool,
        pool_share_bits = terms.pool_share_bits,
        fee_bps = terms.fee_bps,
        min_payout = terms.min_payout,
        scheme = %terms.scheme,
        "working for a pool (terms as the pool states them)"
    );
    Ok(terms.pool_share_bits)
}

/// The answer of an engine choice: the table and what was chosen for it (`None`: no usable engine).
type ChoiceDone = ((u32, u32), anyhow::Result<Option<Plan>>);

/// Chooses the engine of a table on its own task, and sends the answer to `done`. The choice downloads a package, loads the engine, checks
/// it and measures its rate: minutes in the worst case, during which the loop must keep serving shutdown, blocks and the work stream
/// (review 2026-12-19, M-1).
fn spawn_choice(
    done: &UnboundedSender<ChoiceDone>,
    node: &NodeConn,
    packages: &Arc<Packages>,
    key: (u32, u32),
    rarity_bits: i64,
    es: EngineSettings,
    retired: Option<Plan>,
) {
    let (done, mut node, packages) = (done.clone(), node.clone(), Arc::clone(packages));
    tokio::spawn(async move {
        // The engines measured before are unloaded first (a library is loaded once), when their workers have left.
        for choice in retired.into_iter().flatten() {
            if let Choice::Native(engine) | Choice::Gpu(engine, ..) = choice {
                while Arc::strong_count(&engine) > 1 {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
        let result = choose_engine(&mut node, &packages, key, rarity_bits, es).await;
        let _ = done.send((key, result));
    });
}

/// The move of the rarity (2 bits) after which the automatic mode measures a table again.
const REMEASURE_BITS: i64 = 2 * 65_536;

/// The engine of each table this miner has met, the choice in progress, and the latest work that waits for it (review 2026-12-19, M-1).
struct Engines {
    chosen: BTreeMap<(u32, u32), Option<Plan>>,
    choosing: Option<(u32, u32)>,
    waiting: Option<Work>,
    done: UnboundedSender<ChoiceDone>,
    settings: EngineSettings,
    /// The rarity each table's engines were measured at, and the engines to unload before the next measure.
    measured: BTreeMap<(u32, u32), i64>,
    retired: Option<Plan>,
    /// Cards whose engine failed while mining: left out until the miner is restarted.
    lost: BTreeSet<u32>,
}

impl Engines {
    fn table_of(work: &Work) -> (u32, u32) {
        (work.template.table_id, work.template.table_version)
    }

    fn start(&mut self, key: (u32, u32), rarity_bits: i64, node: &NodeConn, packages: &Arc<Packages>) {
        self.choosing = Some(key);
        self.measured.insert(key, rarity_bits);
        let mut settings = self.settings.clone();
        settings.gpus.retain(|card| !self.lost.contains(card));
        spawn_choice(&self.done, node, packages, key, rarity_bits, settings, self.retired.take());
    }

    /// A new template. Returns the work when the engine of its table is known; otherwise the work waits here (only the latest one) and the
    /// choice is started, unless one is already under way.
    fn on_work(&mut self, work: Work, node: &NodeConn, packages: &Arc<Packages>, cell: &StatusCell) -> Option<Work> {
        let key = Self::table_of(&work);
        // In the automatic mode the rates depend on the rarity (a rarer target means fewer hits to re-compute): measure again when it moved.
        let automatic = !self.settings.gpus.is_empty() && !self.settings.simultaneous && !self.settings.gpu_only;
        let moved = self
            .measured
            .get(&key)
            .is_some_and(|m| (miner_core::engine_rarity(work.template.rarity_bits) - m).abs() >= REMEASURE_BITS);
        let has_lost = self.chosen.get(&key).and_then(Option::as_ref).is_some_and(|plan| {
            plan.iter().any(|c| matches!(c.device(), Device::Gpu(card) if self.lost.contains(&card)))
        });
        if (has_lost || (automatic && moved)) && self.choosing.is_none() {
            self.retired = self.chosen.remove(&key).flatten();
        }
        if self.chosen.contains_key(&key) {
            return Some(work);
        }
        update(cell, |st| {
            st.height = Some(work.template.height);
            st.table = Some(key);
            st.difficulty_bits = Some(work.template.difficulty_bits);
            st.mining_table = false;
            st.loading_engine = true;
        });
        if self.choosing.is_none() {
            self.start(key, miner_core::engine_rarity(work.template.rarity_bits), node, packages);
        }
        self.waiting = Some(work);
        None
    }

    /// The answer of a choice. Returns the waiting work when its table now has an engine; starts the next choice when it needs one.
    ///
    /// # Errors
    /// The choice failed.
    fn on_choice(
        &mut self,
        (key, result): ChoiceDone,
        node: &NodeConn,
        packages: &Arc<Packages>,
    ) -> anyhow::Result<Option<Work>> {
        self.choosing = None;
        let choice = result?;
        if choice.is_none() {
            tracing::warn!(
                table = key.0,
                version = key.1,
                "no engine for this table; its blocks are left to other miners"
            );
        }
        self.chosen.insert(key, choice);
        let Some(work) = self.waiting.take() else { return Ok(None) };
        let wanted = Self::table_of(&work);
        if self.chosen.contains_key(&wanted) {
            return Ok(Some(work));
        }
        self.start(wanted, miner_core::engine_rarity(work.template.rarity_bits), node, packages);
        self.waiting = Some(work);
        Ok(None)
    }
}

/// Starts the workers on `work` with the engine remembered for its table, and updates the status. `None` when no engine mines the table.
fn begin_work(
    work: Work,
    choices: &BTreeMap<(u32, u32), Option<Plan>>,
    cell: &StatusCell,
    s: &Settings,
    meters: &Meters,
    sinks: &Sinks,
    pool_bits: Option<u32>,
) -> anyhow::Result<Option<Job>> {
    let key = (work.template.table_id, work.template.table_version);
    update(cell, |st| {
        st.height = Some(work.template.height);
        st.table = Some(key);
        st.difficulty_bits = Some(work.template.difficulty_bits);
        st.mining_table = matches!(choices.get(&key), Some(Some(_)));
        st.loading_engine = false;
        let mut active: Vec<Device> =
            choices.get(&key).and_then(Option::as_ref).map_or_default(|p| p.iter().map(Choice::device).collect());
        active.sort_unstable();
        active.dedup();
        st.device_rates = active
            .iter()
            .map(|d| {
                let device = d.to_string();
                let attempts_per_second =
                    st.device_rates.iter().find(|r| r.device == device).map_or(0, |r| r.attempts_per_second);
                DeviceRate { device, attempts_per_second }
            })
            .collect();
    });
    let Some(Some(plan)) = choices.get(&key) else {
        tracing::debug!(height = work.template.height, table = key.0, "no engine for the drawn table; waiting");
        return Ok(None);
    };
    tracing::info!(
        height = work.template.height,
        table = key.0,
        difficulty_bits = work.template.difficulty_bits,
        rarity_bits = work.template.rarity_bits,
        "new work"
    );
    Ok(Some(start_job(work, plan, s.threads, s.batch, meters, sinks, pool_bits)?))
}

/// Stops the downloads of a miner that ends, however it ends.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Records the end of one block publication; true when the number of blocks asked for (`--blocks`) is reached.
fn block_result(
    result: anyhow::Result<(u64, Hash, String)>,
    cell: &StatusCell,
    published: &mut u64,
    goal: Option<u64>,
) -> bool {
    match result {
        Ok((height, hash, outcome)) => {
            *published += 1;
            record_block(cell, height, &hash);
            tracing::info!(height, hash = %hex::encode(hash), status = %outcome, "block published");
            goal.is_some_and(|n| *published >= n)
        }
        Err(e) => {
            tracing::warn!(error = %e, "candidate not published");
            false
        }
    }
}

/// No work for this long (a block comes every 120 s) and the link is treated as dead: the miner stops with an error, and the command line
/// and the desktop app reconnect (review 2026-12-19, M-2).
const NO_WORK_RECONNECT: Duration = Duration::from_secs(300);

/// Whether a link that has delivered no work for `idle` is to be dropped and opened again.
fn link_looks_dead(idle: Duration) -> bool {
    idle >= NO_WORK_RECONNECT
}

/// A quiet stream is not an error by itself, but the person running the miner should be told that nothing is coming in, and a stream
/// that stays quiet for [`NO_WORK_RECONNECT`] is given up so that the miner reconnects.
fn check_idle(last_work: Instant, idle_warned: &mut Instant) -> anyhow::Result<()> {
    let idle = last_work.elapsed();
    if link_looks_dead(idle) {
        tracing::warn!(
            seconds = idle.as_secs(),
            "no work from the node for too long: the link looks dead; reconnecting"
        );
        bail!("no work from the node for {} s: the link looks dead", idle.as_secs());
    }
    if idle >= Duration::from_secs(60) && idle_warned.elapsed() >= Duration::from_secs(60) {
        *idle_warned = Instant::now();
        tracing::warn!(
            seconds = idle.as_secs(),
            "no new work from the node: waiting for a block or a working connection"
        );
    }
    Ok(())
}

#[allow(clippy::too_many_lines, reason = "one loop over the events of a connection")]
async fn mine_inner(
    s: Settings,
    shutdown: impl std::future::Future<Output = ()>,
    cell: &StatusCell,
) -> anyhow::Result<()> {
    tracing::info!(endpoint = %s.endpoint, "connecting to the node");
    let channel = connect_channel(&s.endpoint).await.with_context(|| format!("connecting to {}", s.endpoint))?;
    // In pool mode every call says which worker it is (the payout address); solo it adds nothing.
    let (mut node, mut pool_client) = connections(channel, s.pool.as_ref().map(|_| s.payout.as_str()))?;
    let info = node.get_network_info(pb::Empty {}).await?.into_inner();
    let network = Network::from_chain_id(info.chain_id).context("unknown chain id")?;
    let payout = s.payout.clone();
    check_address(&payout, network, &info.network, "payout address")?;
    // The address every template must pay: the pool's, or the miner's own.
    let pays = s.pool.clone().unwrap_or_else(|| payout.clone());
    let pool_bits = match &s.pool {
        Some(pool) => Some(pool_terms(&mut pool_client, pool, network, &info.network, &s.endpoint).await?),
        None => None,
    };
    tracing::info!(network = %info.network, height = info.height, threads = s.threads, %payout, pool = ?s.pool, "connected");
    update(cell, |st| {
        st.network = Some(info.network.clone());
        st.payout = Some(payout.clone());
        st.pool.clone_from(&s.pool);
    });
    let route = if pool_bits.is_some() { ShareRoute::Pool(pool_client) } else { ShareRoute::Node(node.clone()) };

    let (sources, release_key) = launch::package_defaults(network, s.sources.clone(), s.release_key);
    let packages = Arc::new(Packages::new(s.cache.clone(), sources, s.local_packages.clone(), release_key, network));
    let _cancel_downloads = CancelOnDrop(packages.cancel_flag());
    let engine_settings = EngineSettings::of(&s);
    let request = pb::TemplateRequest { miner: pays.clone(), short_body: true };
    let mut stream = node.subscribe_work(request.clone()).await?.into_inner();
    let mut held = Held::default();
    tracing::info!("connected to the work stream: waiting for the node's first block template");
    let mut last_work = Instant::now();
    let mut idle_warned = Instant::now();
    let meters = Meters::new(&s.gpus);
    let (found_tx, mut found_rx) = unbounded_channel::<Found>();
    let (share_tx, mut share_rx) = unbounded_channel::<Found>();
    // Blocks go out from their own tasks (they may wait and try again); the answers come back here.
    let (done_tx, mut done_rx) = unbounded_channel::<anyhow::Result<(u64, Hash, String)>>();
    let mut share_limiter = ShareLimiter::new(Instant::now());
    let (lost_tx, mut lost_rx) = unbounded_channel::<u32>();
    let sinks = Sinks { blocks: found_tx, shares: share_tx, lost: lost_tx };
    warn_about_cards(&s.gpus);
    let shares_verified = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let shares_refused = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let shares_away = Arc::new(TurnedAway::default());
    let mut job: Option<Job> = None;
    // The work of the running job, kept to search it again when the node refuses its block, and when to do so.
    let mut current: Option<Work> = None;
    let mut retry_at: Option<Instant> = None;
    // The engine of a table is chosen on its own task; the latest work waits for it.
    let (choice_tx, mut choice_rx) = unbounded_channel::<ChoiceDone>();
    let mut engines = Engines {
        chosen: BTreeMap::new(),
        choosing: None,
        waiting: None,
        done: choice_tx,
        settings: engine_settings,
        measured: BTreeMap::new(),
        retired: None,
        lost: BTreeSet::new(),
    };
    let mut published = 0u64;
    // The status follows every second; the log line every ten.
    let mut report = tokio::time::interval(Duration::from_secs(1));
    let mut reporter = Reporter::new();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            message = stream.message() => {
                let Some(reply) = message? else { bail!("the node closed the work stream") };
                let work = match work_from(&reply, &mut held) {
                    Ok(work) => work,
                    // A shortened body that does not rebuild: a new stream starts again from a full one.
                    Err(e) if reply.delta => {
                        tracing::warn!(error = %e, "the node's shortened template did not rebuild: asking for a full one");
                        (stream, held) = (node.subscribe_work(request.clone()).await?.into_inner(), Held::default());
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                last_work = Instant::now();
                // Safety rule: never work for an address other than the one this miner is set up for (its own, or its pool's).
                check_template_pays(&work.template.miner, network, &pays, pool_bits.is_some())?;
                if job.as_ref().is_some_and(|j| j.template_hash == work.template_hash) {
                    continue;
                }
                job = None;
                (current, retry_at) = (None, None);
                if let Some(work) = engines.on_work(work, &node, &packages, cell) {
                    current = Some(work.clone());
                    job = begin_work(work, &engines.chosen, cell, &s, &meters, &sinks, pool_bits)?;
                }
            }
            Some(answer) = choice_rx.recv() => {
                if let Some(work) = engines.on_choice(answer, &node, &packages)? {
                    current = Some(work.clone());
                    job = begin_work(work, &engines.chosen, cell, &s, &meters, &sinks, pool_bits)?;
                }
            }
            Some(card) = lost_rx.recv() => {
                if engines.lost.insert(card) {
                    tracing::error!(device = card, "a graphics card failed: it is left out until the miner is restarted");
                    job = None;
                    if let Some(work) = current.take().and_then(|work| engines.on_work(work, &node, &packages, cell)) {
                        current = Some(work.clone());
                        job = begin_work(work, &engines.chosen, cell, &s, &meters, &sinks, pool_bits)?;
                    }
                }
            }
            Some(share) = share_rx.recv() => offer_share(&mut share_limiter, &route, &share, &shares_verified, &shares_refused, &shares_away),
            Some(found) = found_rx.recv() => spawn_publish(&node, &done_tx, found),
            Some(result) = done_rx.recv() => {
                // The job stopped when it found this block: without a new search the miner would sit idle until the chain moves, which at
                // height 0 may never happen (a block found before the genesis time is refused).
                if result.is_err() && job.as_ref().is_some_and(Job::ended) {
                    retry_at = Some(Instant::now() + REFUSED_BLOCK_PAUSE);
                }
                if block_result(result, cell, &mut published, s.blocks) {
                    break;
                }
            }
            _ = report.tick() => {
                if retry_at.is_some_and(|at| Instant::now() >= at) {
                    retry_at = None;
                    if let Some(work) = current.clone() {
                        job = begin_work(work, &engines.chosen, cell, &s, &meters, &sinks, pool_bits)?;
                    }
                }
                reporter.tick(&meters, &shares_verified, &shares_refused, &shares_away, published, cell);
                check_idle(last_work, &mut idle_warned)?;
            }
            () = &mut shutdown => break,
        }
    }
    drop(job);
    tracing::info!(published, attempts = meters.total(|s| &s.attempts), "stopped");
    Ok(())
}

#[cfg(test)]
mod send_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NONE: [Duration; 3] = [Duration::ZERO; 3];

    /// B8: a share turned away without being checked is sent again, and what became of it is counted.
    #[tokio::test]
    async fn a_share_turned_away_for_now_is_sent_again_and_counted() {
        let delays = [Duration::from_millis(1); 2];
        let away = TurnedAway::default();
        let read = |c: &std::sync::atomic::AtomicU64| c.load(Ordering::Relaxed);
        let busy = || tonic::Status::resource_exhausted("the node is busy checking shares");
        let mut calls = 0;
        let kept = submit_counting(&delays, &away, || {
            calls += 1;
            let n = calls;
            async move { if n < 3 { Err(busy()) } else { Ok(n) } }
        })
        .await;
        assert_eq!(kept.unwrap(), 3);
        assert_eq!((read(&away.total), read(&away.lost), read(&away.waiting)), (1, 0, 0));

        let mut calls = 0;
        let lost: Result<(), _> = submit_counting(&delays, &away, || {
            calls += 1;
            async { Err(busy()) }
        })
        .await;
        assert!(lost.is_err());
        assert_eq!((calls, read(&away.total), read(&away.lost), read(&away.waiting)), (3, 2, 1, 0));

        for status in [
            tonic::Status::resource_exhausted("too many refused shares from this address: try again later"),
            tonic::Status::invalid_argument("the share does not replay"),
        ] {
            let mut calls = 0;
            let answer: Result<(), _> = submit_counting(&delays, &away, || {
                calls += 1;
                let status = status.clone();
                async move { Err(status) }
            })
            .await;
            assert!(answer.is_err());
            assert_eq!(calls, 1, "not sent again");
        }
        assert_eq!(read(&away.total), 2, "neither is honest work turned away for now");

        away.waiting.store(MAX_SHARES_WAITING, Ordering::Relaxed);
        let mut calls = 0;
        let full: Result<(), _> = submit_counting(&delays, &away, || {
            calls += 1;
            async { Err(busy()) }
        })
        .await;
        assert!(full.is_err());
        assert_eq!((calls, read(&away.lost)), (1, 2), "too many waiting: given up at once");
    }

    /// A block the node refused for its rate limit used to be lost for good (the chain then waited 16 minutes for it).
    #[tokio::test]
    async fn a_block_refused_for_now_is_sent_again_until_the_node_takes_it() {
        let calls = AtomicUsize::new(0);
        let answer = retry_passing(&NONE, || {
            let n = calls.fetch_add(1, Ordering::SeqCst);
            async move { if n < 2 { Err(tonic::Status::resource_exhausted("rate limited")) } else { Ok(n) } }
        })
        .await;
        assert_eq!(answer.unwrap(), 2);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_refusal_that_will_not_pass_is_not_repeated_and_a_passing_one_stops_after_the_last_delay() {
        let calls = AtomicUsize::new(0);
        let refused: Result<(), _> = retry_passing(&NONE, || {
            calls.fetch_add(1, Ordering::SeqCst);
            async { Err(tonic::Status::invalid_argument("the block is not valid")) }
        })
        .await;
        assert_eq!(refused.unwrap_err().code(), tonic::Code::InvalidArgument);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let calls = AtomicUsize::new(0);
        let busy: Result<(), _> = retry_passing(&NONE, || {
            calls.fetch_add(1, Ordering::SeqCst);
            async { Err(tonic::Status::unavailable("busy")) }
        })
        .await;
        assert_eq!(busy.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(calls.load(Ordering::SeqCst), 1 + NONE.len());
    }

    #[test]
    fn shares_stay_under_the_rate_cap_and_the_bucket_refills() {
        let start = Instant::now();
        let mut limiter = ShareLimiter::new(start);
        // A flood in one instant: only the burst goes out.
        let sent = (0..1_000).filter(|_| limiter.allow(start)).count();
        assert_eq!(sent, 20);
        assert_eq!(limiter.dropped, 980);
        // Half a second later, half a burst is back, and again half a second after that; ten seconds later, a full burst.
        let sent = (0..1_000).filter(|_| limiter.allow(start + Duration::from_millis(500))).count();
        assert_eq!(sent, 10);
        let sent = (0..1_000).filter(|_| limiter.allow(start + Duration::from_millis(1_000))).count();
        assert_eq!(sent, 10);
        let sent = (0..1_000).filter(|_| limiter.allow(start + Duration::from_secs(10))).count();
        assert_eq!(sent, 20);
    }
}

#[cfg(test)]
mod tls_tests {
    use super::connect_channel;

    /// The first real testnet run failed with "Connecting to HTTPS without TLS enabled": the client was built without TLS.
    /// An https endpoint must now fail for a network reason (nothing listens here), never for a missing TLS feature.
    #[tokio::test]
    async fn an_https_endpoint_is_never_refused_for_a_missing_tls_feature() {
        let error = connect_channel("https://127.0.0.1:9").await.unwrap_err();
        let text = format!("{error:?}");
        assert!(!text.contains("without TLS enabled"), "{text}");
    }
}

#[cfg(test)]
mod probe_tests {
    use super::{PROBE_BUDGET_MICROS, Probe, probe_done};

    const GPU: Probe = Probe { start: 256, enough: 8_192, max: 262_144 };
    const CPU: Probe = Probe { start: 64, enough: 64, max: 16_384 };

    /// ATM-03 on a card: one attempt takes about 4 s, so 256 attempts take about 4 s too. That slow first batch must not end the probe (it measured 61 attempts per second
    /// and the processor was chosen over a card that does about 2,400).
    #[test]
    fn a_slow_small_gpu_batch_does_not_end_the_probe() {
        assert!(!probe_done(GPU, 256, 4_200_000, 4_200_000));
        assert!(!probe_done(GPU, 1_024, 4_200_000, 8_400_000));
    }

    #[test]
    fn a_gpu_probe_ends_on_a_big_enough_batch_that_takes_long_enough_or_on_its_budget() {
        assert!(probe_done(GPU, 16_384, 450_000, 1_000_000));
        assert!(!probe_done(GPU, 16_384, 300_000, 1_000_000), "a fast big batch grows again");
        assert!(probe_done(GPU, 4_096, 4_200_000, PROBE_BUDGET_MICROS), "the whole probe is bounded");
        assert!(probe_done(GPU, GPU.max, 1, 1), "the largest batch always ends it");
    }

    /// The processor probe stops exactly as before: 0.4 s on a batch of at least 64, or the largest batch.
    #[test]
    fn the_cpu_probe_is_unchanged() {
        assert!(probe_done(CPU, 64, 400_000, 400_000));
        assert!(!probe_done(CPU, 64, 399_999, 399_999));
        assert!(probe_done(CPU, 64, 1_600_000, 1_600_000));
        assert!(probe_done(CPU, CPU.max, 1, 1));
    }
}

#[cfg(test)]
mod pool_mode_tests {
    use super::*;
    use std::pin::Pin;

    use futures::{Stream, StreamExt};
    use swanomaly_rpc::grpc::pb::node_server::{Node, NodeServer};
    use swanomaly_rpc::grpc::pb::pool_server::{Pool, PoolServer};
    use tonic::{Request, Response, Status};

    const NET: Network = Network::Devnet;

    fn address(byte: u8) -> (Address, String) {
        let a = Address::from_ed25519_public_key(&[byte; 32]);
        let text = a.encode(NET).unwrap();
        (a, text)
    }

    #[test]
    fn a_template_must_pay_exactly_the_expected_address() {
        let (mine, mine_text) = address(1);
        let (other, other_text) = address(2);
        assert!(check_template_pays(&mine, NET, &mine_text, false).is_ok());
        assert!(check_template_pays(&mine, NET, &mine_text, true).is_ok());
        let solo = check_template_pays(&other, NET, &mine_text, false).unwrap_err().to_string();
        assert!(solo.contains(&other_text) && solo.contains(&mine_text) && solo.contains("payout address"), "{solo}");
        let pooled = check_template_pays(&other, NET, &mine_text, true).unwrap_err().to_string();
        assert!(pooled.contains("pool address") && pooled.contains(&other_text), "{pooled}");
        // An address of another network is not an address to work for.
        assert!(check_template_pays(&mine, Network::Mainnet, &mine_text, false).is_err());
        assert!(check_template_pays(&mine, NET, "not-an-address", false).is_err());
    }

    #[test]
    fn hybrid_and_classical_payout_and_pool_addresses_are_accepted() {
        // A real hybrid (version 0x01) devnet address: the vector shared by the node, the Rust and the TypeScript wallets.
        const HYBRID: &str = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh";
        let (classical, classical_text) = address(1);
        let hybrid = check_address(HYBRID, NET, "devnet", "payout address").unwrap();
        assert_eq!(hybrid.0[0], 0x01);
        assert_eq!(hybrid.encode(NET).unwrap(), HYBRID);
        assert_eq!(check_address(&classical_text, NET, "devnet", "payout address").unwrap(), classical);
        assert_eq!(classical.0[0], 0x00);
        // The pool address check is the same function.
        assert!(check_address(HYBRID, NET, "devnet", "pool address").is_ok());
        // A hybrid address works as the expected address of a template, solo or in a pool.
        assert!(check_template_pays(&hybrid, NET, HYBRID, false).is_ok());
        assert!(check_template_pays(&hybrid, NET, HYBRID, true).is_ok());
        assert!(
            check_template_pays(&classical, NET, HYBRID, false).is_err(),
            "a template that pays the classical address is not the hybrid payout"
        );
        // The day the mainnet replaces the testnet on the same hosts, an installed testnet app must not mine against it: its payout address is refused, in both directions.
        let testnet_address = "tswnm1qykumqqt6d5eu54uunnde3santfps802pq8lg76l";
        let mainnet_address = "swnm1qqla7s8alywljd5cr9yvsugfcdvzhumjqcnhv6yc";
        let e = check_address(testnet_address, Network::Mainnet, "mainnet", "payout address").unwrap_err().to_string();
        assert!(e.contains("payout address is not a mainnet address"), "{e}");
        assert!(check_address(mainnet_address, Network::Testnet, "testnet", "payout address").is_err());
        assert!(check_address(testnet_address, Network::Testnet, "testnet", "payout address").is_ok());
        assert!(check_address(mainnet_address, Network::Mainnet, "mainnet", "payout address").is_ok());
        // Another network, a corrupted checksum, a truncated address and an unknown version are refused.
        let e = check_address(HYBRID, Network::Testnet, "testnet", "payout address").unwrap_err().to_string();
        assert!(e.contains("payout address is not a testnet address"), "{e}");
        let mut bad = HYBRID.to_string();
        let last = bad.pop().unwrap();
        bad.push(if last == 'q' { 'p' } else { 'q' });
        assert!(check_address(&bad, NET, "devnet", "payout address").is_err());
        assert!(check_address(&HYBRID[..HYBRID.len() - 4], NET, "devnet", "payout address").is_err());
        assert!(check_address("", NET, "devnet", "pool address").is_err());
        let mut unknown = hybrid.0;
        unknown[0] = 0x02;
        let text = bech32_text(&unknown);
        assert!(check_address(&text, NET, "devnet", "payout address").is_err(), "version 0x02 is not an address");
    }

    /// Bech32m text of raw address bytes on the devnet, to build an address of an unknown version.
    fn bech32_text(bytes: &[u8; 21]) -> String {
        use bech32::{Bech32m, Hrp};
        bech32::encode::<Bech32m>(Hrp::parse("dswnm").unwrap(), bytes).unwrap()
    }

    #[test]
    fn counted_statuses_and_the_worker_header() {
        assert!(share_counted("kept") && share_counted("pool_share"));
        assert!(!share_counted("already_known") && !share_counted("stale") && !share_counted(""));
        let mut pooled = WorkerHeader("dswnm1abc".parse().ok());
        let request = pooled.call(tonic::Request::new(())).unwrap();
        assert_eq!(request.metadata().get(WORKER_HEADER).and_then(|v| v.to_str().ok()), Some("dswnm1abc"));
        let mut solo = WorkerHeader(None);
        assert!(solo.call(tonic::Request::new(())).unwrap().metadata().get(WORKER_HEADER).is_none());
    }

    /// A node that serves one template paying `pays`, and nothing else the miner needs before it checks the template.
    struct Fake {
        pays: Address,
        pool: String,
        /// Every byte of the genesis hash it reports.
        genesis: u8,
        /// The height it reports.
        height: u64,
        /// Work streams asked for: which node a miner mines on.
        works: Arc<std::sync::atomic::AtomicUsize>,
        /// Easy blocks, the first submission refused: counts the submissions.
        refuses_once: Option<Arc<std::sync::atomic::AtomicUsize>>,
    }

    type WorkStream = Pin<Box<dyn Stream<Item = Result<pb::TemplateReply, Status>> + Send>>;
    type TipStream = Pin<Box<dyn Stream<Item = Result<pb::Tip, Status>> + Send>>;

    fn no<T>() -> Result<Response<T>, Status> {
        Err(Status::unimplemented("not part of this test"))
    }

    #[tonic::async_trait]
    impl Node for Fake {
        async fn get_block(&self, _: Request<pb::BlockRequest>) -> Result<Response<pb::BlockReply>, Status> {
            no()
        }
        async fn get_header(&self, _: Request<pb::BlockRequest>) -> Result<Response<pb::HeaderReply>, Status> {
            no()
        }
        async fn get_account(&self, _: Request<pb::AccountRequest>) -> Result<Response<pb::AccountReply>, Status> {
            no()
        }
        async fn get_balance_at(
            &self,
            _: Request<pb::BalanceAtRequest>,
        ) -> Result<Response<pb::BalanceAtReply>, Status> {
            no()
        }
        async fn send_transaction(&self, _: Request<pb::RawRequest>) -> Result<Response<pb::TransactionReply>, Status> {
            no()
        }
        async fn get_template(&self, _: Request<pb::TemplateRequest>) -> Result<Response<pb::TemplateReply>, Status> {
            no()
        }
        type SubscribeWorkStream = WorkStream;
        async fn subscribe_work(&self, _: Request<pb::TemplateRequest>) -> Result<Response<WorkStream>, Status> {
            self.works.fetch_add(1, Ordering::SeqCst);
            // `real_devices_mine_together` alone sets this: a table of its package, and a block too hard to be found.
            let real = std::env::var_os("SWN_REAL_PACKAGE").is_some();
            let table = if real { 1004 } else { 1011 };
            let template = Template {
                version: 1,
                chain_id: NET.chain_id(),
                height: 1,
                prev_hash: [0; 32],
                timestamp: 0,
                table_id: table,
                table_version: 1,
                difficulty_bits: if real {
                    48 * 65_536
                } else if self.refuses_once.is_some() {
                    65_536
                } else {
                    14 * 65_536
                },
                rarity_bits: std::env::var("SWN_REAL_RARITY").ok().and_then(|r| r.parse::<i64>().ok()).unwrap_or(8)
                    * 65_536,
                flags: 0,
                tx_root: [0; 32],
                share_root: [0; 32],
                state_root: [0; 32],
                miner: self.pays,
            };
            let reply = pb::TemplateReply {
                height: 1,
                table_id: table,
                table_version: 1,
                difficulty_bits: template.difficulty_bits,
                rarity_bits: template.rarity_bits,
                hash_bits: 6 * 65_536,
                template_hash: template.hash().unwrap().to_vec(),
                template: encode(&template).unwrap(),
                transactions: borsh::to_vec(&Vec::<swanomaly_primitives::transaction::SignedTransaction>::new())
                    .unwrap(),
                share_payouts: borsh::to_vec(&Vec::<swanomaly_primitives::block::ShareLeaf>::new()).unwrap(),
                ..Default::default()
            };
            let stream = futures::stream::iter([Ok(reply)]).chain(futures::stream::pending());
            Ok(Response::new(Box::pin(stream)))
        }
        async fn submit_block(&self, _: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
            let Some(calls) = &self.refuses_once else { return no() };
            if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                return Err(Status::invalid_argument("invalid block: timestamp: timestamp too far ahead"));
            }
            Ok(Response::new(pb::SubmitReply { hash: vec![7; 32], status: "extended".into() }))
        }
        async fn submit_share(&self, _: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
            no()
        }
        async fn get_table_registry(&self, _: Request<pb::Empty>) -> Result<Response<pb::RegistryReply>, Status> {
            Ok(Response::new(pb::RegistryReply { tables: vec![], sponsorships: vec![] }))
        }
        async fn get_difficulty(&self, _: Request<pb::Empty>) -> Result<Response<pb::DifficultyReply>, Status> {
            no()
        }
        async fn get_draw(&self, _: Request<pb::Empty>) -> Result<Response<pb::DrawReply>, Status> {
            no()
        }
        async fn get_network_info(&self, _: Request<pb::Empty>) -> Result<Response<pb::NetworkInfoReply>, Status> {
            Ok(Response::new(pb::NetworkInfoReply {
                chain_id: NET.chain_id(),
                network: NET.hrp().into(),
                genesis_hash: vec![self.genesis; 32],
                height: self.height,
                tip: vec![0; 32],
                peers: 0,
                mempool_transactions: 0,
                mempool_bytes: 0,
                protocol_version: 1,
            }))
        }
        type SubscribeTipsStream = TipStream;
        async fn subscribe_tips(&self, _: Request<pb::Empty>) -> Result<Response<TipStream>, Status> {
            no()
        }
        async fn get_supply(&self, _: Request<pb::Empty>) -> Result<Response<pb::SupplyReply>, Status> {
            no()
        }
        async fn get_models(&self, _: Request<pb::Empty>) -> Result<Response<pb::ModelsReply>, Status> {
            no()
        }
        async fn get_model_weights(
            &self,
            _: Request<pb::ModelWeightsRequest>,
        ) -> Result<Response<pb::ModelWeightsReply>, Status> {
            no()
        }
    }

    #[tonic::async_trait]
    impl Pool for Fake {
        async fn submit_pool_share(&self, _: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
            no()
        }
        async fn get_pool_info(&self, _: Request<pb::Empty>) -> Result<Response<pb::PoolInfoReply>, Status> {
            Ok(Response::new(pb::PoolInfoReply {
                pool_address: self.pool.clone(),
                pool_share_bits: 4,
                fee_bps: 0,
                min_payout: 0,
                scheme: "test".into(),
            }))
        }
    }

    /// Serves the fake node, with the Pool service next to it when `pool` is set.
    async fn serve(pays: Address, pool: Option<String>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
        let node = NodeServer::new(Fake {
            pays,
            pool: String::new(),
            genesis: 0,
            height: 0,
            works: Arc::default(),
            refuses_once: None,
        });
        let mut server = tonic::transport::Server::builder();
        if let Some(pool) = pool {
            let router = server.add_service(node).add_service(PoolServer::new(Fake {
                pays,
                pool,
                genesis: 0,
                height: 0,
                works: Arc::default(),
                refuses_once: None,
            }));
            tokio::spawn(router.serve_with_incoming(incoming));
        } else {
            tokio::spawn(server.add_service(node).serve_with_incoming(incoming));
        }
        url
    }

    fn settings(endpoint: String, payout: String, pool: Option<String>, dir: &std::path::Path) -> Settings {
        Settings {
            endpoint,
            payout,
            threads: 1,
            batch: 4,
            blocks: None,
            cache: dir.to_path_buf(),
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

    async fn run(s: Settings) -> anyhow::Error {
        let status = Arc::new(Mutex::new(MinerStatus::default()));
        let out = tokio::time::timeout(Duration::from_secs(30), mine(s, std::future::pending(), status)).await;
        out.expect("the miner must refuse before the timeout").unwrap_err()
    }

    /// An engine that records its seeds, and fails after `good` batches.
    struct Recording {
        seeds: Vec<[u8; 32]>,
        good: usize,
        stop: Arc<AtomicBool>,
    }

    impl Engine for Recording {
        fn table(&self) -> (u32, u32) {
            (1011, 1)
        }

        fn run_batch(
            &mut self,
            seeds: &[[u8; 32]],
            _: i64,
            out: &mut [swanomaly_tsf::EngineResult],
        ) -> Result<(), swanomaly_tsf::SimError> {
            if self.good == 0 {
                return Err(swanomaly_tsf::SimError::Unsupported);
            }
            self.good -= 1;
            if self.good == 0 && seeds.len() > 4 {
                self.stop.store(true, Ordering::Relaxed);
            }
            self.seeds.extend_from_slice(seeds);
            out.fill(swanomaly_tsf::EngineResult::default());
            Ok(())
        }
    }

    fn some_work() -> Arc<Work> {
        let template = Template {
            version: 1,
            chain_id: NET.chain_id(),
            height: 1,
            prev_hash: [0; 32],
            timestamp: 0,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 48 * 65_536,
            rarity_bits: 8 * 65_536,
            flags: 0,
            tx_root: [0; 32],
            share_root: [0; 32],
            state_root: [0; 32],
            miner: address(1).0,
        };
        let template_hash = template.hash().unwrap();
        Arc::new(Work { template, template_hash, transactions: Vec::new(), share_payouts: Vec::new() })
    }

    fn quiet_sinks() -> Sinks {
        Sinks { blocks: unbounded_channel().0, shares: unbounded_channel().0, lost: unbounded_channel().0 }
    }

    #[test]
    fn two_cards_on_one_template_never_try_the_same_seed() {
        let work = some_work();
        let run = || {
            let stop = Arc::new(AtomicBool::new(false));
            let mut engine = Recording { seeds: Vec::new(), good: 50, stop: Arc::clone(&stop) };
            assert!(!run_worker(&work, &mut engine, 64, &stop, &Stats::default(), &quiet_sinks(), None));
            engine.seeds
        };
        let (a, b) = std::thread::scope(|s| {
            let (a, b) = (s.spawn(run), s.spawn(run));
            (a.join().unwrap(), b.join().unwrap())
        });
        let all: std::collections::HashSet<_> = a.iter().chain(&b).collect();
        assert_eq!((a.len(), b.len(), all.len()), (3_200, 3_200, 6_400));
    }

    #[test]
    fn a_failing_engine_is_reported_and_the_others_are_not() {
        let stop = Arc::new(AtomicBool::new(false));
        let mut engine = Recording { seeds: Vec::new(), good: 2, stop: Arc::clone(&stop) };
        let stats = Stats::default();
        assert!(run_worker(&some_work(), &mut engine, 4, &stop, &stats, &quiet_sinks(), None));
        assert_eq!(stats.attempts.load(Ordering::Relaxed), 8);
        assert!(!stop.load(Ordering::Relaxed), "the other devices of the job keep mining");
    }

    /// The whole mining path on real hardware, one mode after the other, with the rate of each device. Run alone:
    /// `SWN_REAL_PACKAGE=<ATM-04 devnet package with both engines> cargo test --release -p swanomaly-miner --lib real_devices -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs an NVIDIA card and a package: see the doc comment"]
    async fn real_devices_mine_together() {
        let package = PathBuf::from(std::env::var_os("SWN_REAL_PACKAGE").expect("SWN_REAL_PACKAGE"));
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let cards = nvidia_cards();
        println!("cards {cards:?}");
        assert_ne!(cards, [] as [u32; 0]);
        for (mode, gpus, gpu_only, simultaneous) in [
            ("cpu", Vec::new(), false, false),
            ("gpu", cards.clone(), true, false),
            ("cpu+gpu", cards.clone(), false, true),
            ("auto", cards.clone(), false, false),
            // The first card twice: two loaded instances of the engine library, as two cards need.
            ("two-instances", vec![cards[0], cards[0]], true, false),
            // A card that does not answer (no such index) is left out; the first one mines.
            ("missing-card", vec![cards[0], 7], true, false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (pays, pays_text) = address(1);
            let mut s = settings(serve(pays, None).await, pays_text, None, dir.path());
            (s.threads, s.batch, s.builtin) = (4, 8, false);
            if std::env::var("SWN_REAL_MODE").is_ok_and(|m| m != mode) {
                continue;
            }
            (s.gpus, s.gpu_only, s.simultaneous) = (gpus, gpu_only, simultaneous);
            s.local_packages = vec![package.clone()];
            let status = Arc::new(Mutex::new(MinerStatus::default()));
            let watched = Arc::clone(&status);
            let sample = async {
                tokio::time::sleep(Duration::from_secs(45)).await;
                watched.lock().unwrap().clone()
            };
            let stop = tokio::time::sleep(Duration::from_secs(46));
            let (end, seen) = tokio::join!(mine(s, stop, Arc::clone(&status)), sample);
            end.unwrap();
            let rates: Vec<String> =
                seen.device_rates.iter().map(|r| format!("{}={}", r.device, r.attempts_per_second)).collect();
            println!("MODE {mode}: total={} attempts={} {}", seen.attempts_per_second, seen.attempts, rates.join(" "));
            assert!(
                !rates.is_empty() && seen.device_rates.iter().all(|r| r.attempts_per_second > 0),
                "{mode}: {rates:?}"
            );
        }
    }

    /// Review 2026-12-19, M-2: the request timeout ends a call that gets no answer, but it must not cut the work stream, which stays open
    /// for as long as the node has nothing new to say.
    #[tokio::test]
    async fn the_request_timeout_does_not_cut_the_work_stream() {
        let (pays, _) = address(1);
        let url = serve(pays, None).await;
        let short = LinkTimeouts { request: Duration::from_secs(1), ..LinkTimeouts::default() };
        let channel = connect_channel_with(&url, &short).await.unwrap();
        let mut stream = NodeClient::new(channel)
            .subscribe_work(pb::TemplateRequest { miner: String::new(), short_body: false })
            .await
            .unwrap()
            .into_inner();
        assert!(stream.message().await.unwrap().is_some(), "the first template");
        // Three request timeouts of silence: the stream is still open and quiet (an error here would be a cut stream).
        let quiet = tokio::time::timeout(Duration::from_secs(3), stream.message()).await;
        assert!(quiet.is_err(), "the stream must stay open: {quiet:?}");
    }

    /// A block refused (here: found before the genesis time) must not leave the miner idle until the chain moves: at height 0 it may never.
    #[tokio::test]
    async fn after_a_refused_block_the_same_work_is_searched_again() {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let dir = tempfile::tempdir().unwrap();
        let (pays, pays_text) = address(1);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let node = NodeServer::new(Fake {
            pays,
            pool: String::new(),
            genesis: 0,
            height: 0,
            works: Arc::default(),
            refuses_once: Some(calls.clone()),
        });
        tokio::spawn(
            tonic::transport::Server::builder()
                .add_service(node)
                .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener)),
        );
        let mut s = settings(url, pays_text, None, dir.path());
        s.blocks = Some(1);
        let status = Arc::new(Mutex::new(MinerStatus::default()));
        let out = tokio::time::timeout(Duration::from_secs(60), mine(s, std::future::pending(), status)).await;
        assert!(
            out.is_ok(),
            "the miner stayed idle: {} submission(s)",
            calls.load(std::sync::atomic::Ordering::SeqCst)
        );
        out.unwrap().unwrap();
        assert!(calls.load(std::sync::atomic::Ordering::SeqCst) >= 2);
    }

    #[tokio::test]
    async fn a_solo_miner_refuses_a_template_that_pays_someone_else() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mine_text) = address(1);
        let (other, _) = address(2);
        let url = serve(other, None).await;
        let error = run(settings(url, mine_text, None, dir.path())).await;
        let refused = error.downcast_ref::<TemplateRefused>().expect("a TemplateRefused error");
        assert!(refused.to_string().contains("payout address"), "{refused}");
    }

    #[tokio::test]
    async fn pool_mode_needs_a_pool_on_the_other_side() {
        let dir = tempfile::tempdir().unwrap();
        let (pool, pool_text) = address(3);
        let (_, mine_text) = address(1);
        // A plain node answers the template request but has no Pool service: the miner says so and does not mine.
        let url = serve(pool, None).await;
        let error = run(settings(url, mine_text, Some(pool_text), dir.path())).await;
        assert!(format!("{error:#}").contains("does not answer as a pool"), "{error:#}");
    }

    #[tokio::test]
    async fn a_pool_miner_refuses_a_template_that_does_not_pay_the_pool() {
        let dir = tempfile::tempdir().unwrap();
        let (_, pool_text) = address(3);
        let (other, _) = address(2);
        let (_, mine_text) = address(1);
        // The pool announces itself, then its work stream pays someone else (a pool that tries to redirect the rig).
        let url = serve(other, Some(pool_text.clone())).await;
        let error = run(settings(url, mine_text, Some(pool_text), dir.path())).await;
        let refused = error.downcast_ref::<TemplateRefused>().expect("a TemplateRefused error");
        assert!(refused.to_string().contains("pool address"), "{refused}");
    }

    // The app's own node is the default; while it cannot mine, a remote node does.
    mod fallback {
        use super::*;
        use std::sync::atomic::{AtomicBool, AtomicUsize};

        use tokio::sync::{oneshot, watch};

        use crate::node::{NodeState, NodeStatus, OwnNode, Remote, mine_with_fallback};

        async fn counting(pays: Address, genesis: u8) -> (String, Arc<AtomicUsize>) {
            counting_at(pays, genesis, 0).await
        }

        async fn counting_at(pays: Address, genesis: u8, height: u64) -> (String, Arc<AtomicUsize>) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
            let works = Arc::new(AtomicUsize::new(0));
            let node = NodeServer::new(Fake {
                pays,
                pool: String::new(),
                genesis,
                height,
                works: Arc::clone(&works),
                refuses_once: None,
            });
            tokio::spawn(tonic::transport::Server::builder().add_service(node).serve_with_incoming(incoming));
            (url, works)
        }

        fn figures(state: NodeState) -> NodeStatus {
            NodeStatus { state, height: 1, best_height: if state == NodeState::Synced { 1 } else { 100 }, peers: 1 }
        }

        fn own_node(url: &str, state: NodeState) -> (watch::Sender<NodeStatus>, OwnNode) {
            let (tx, rx) = watch::channel(figures(state));
            (tx, OwnNode { figures: rx, endpoint: url.to_owned(), genesis_hash: "00".repeat(32) })
        }

        struct Run {
            task: tokio::task::JoinHandle<anyhow::Result<()>>,
            stop: oneshot::Sender<()>,
            on_remote: Arc<AtomicBool>,
        }

        fn start(own: Option<OwnNode>, remote: String, payout: String, dir: &std::path::Path) -> Run {
            let (stop, stopped) = oneshot::channel::<()>();
            let on_remote = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&on_remote);
            let dir = dir.to_path_buf();
            let task = tokio::spawn(async move {
                let status = Arc::new(Mutex::new(MinerStatus::default()));
                let remote = Remote { endpoints: remote.split(',').map(str::to_owned).collect(), genesis_hash: None };
                let settings = move || Ok(settings(String::new(), payout.clone(), None, &dir));
                let shutdown = async {
                    let _ = stopped.await;
                };
                Box::pin(mine_with_fallback(own, remote, settings, shutdown, status, flag)).await
            });
            Run { task, stop, on_remote }
        }

        async fn until(what: &str, done: impl Fn() -> bool) {
            let asked = Instant::now();
            while !done() {
                assert!(asked.elapsed() < Duration::from_secs(25), "never happened: {what}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }

        async fn end(run: Run) {
            let _ = run.stop.send(());
            let out = tokio::time::timeout(Duration::from_secs(20), run.task).await.expect("the miner stops");
            out.unwrap().unwrap();
        }

        #[tokio::test]
        async fn mines_remotely_until_the_own_node_is_in_step_and_again_when_it_stops() {
            let dir = tempfile::tempdir().unwrap();
            let (pays, mine_text) = address(1);
            let (own, own_works) = counting(pays, 0).await;
            let (remote, remote_works) = counting(pays, 0).await;
            let (node, view) = own_node(&own, NodeState::Syncing);
            let run = start(Some(view), remote, mine_text, dir.path());
            until("mining on the remote node while syncing", || remote_works.load(Ordering::SeqCst) >= 1).await;
            assert!(run.on_remote.load(Ordering::SeqCst));
            assert_eq!(own_works.load(Ordering::SeqCst), 0, "a node that is catching up hands out no work");
            node.send(figures(NodeState::Synced)).unwrap();
            until("mining on the own node once in step", || own_works.load(Ordering::SeqCst) >= 1).await;
            assert!(!run.on_remote.load(Ordering::SeqCst));
            node.send(figures(NodeState::Stopped)).unwrap();
            until("back on the remote node", || remote_works.load(Ordering::SeqCst) >= 2).await;
            assert!(run.on_remote.load(Ordering::SeqCst));
            end(run).await;
        }

        #[tokio::test]
        async fn an_own_node_in_step_with_stale_peers_only_is_left_for_the_remote_node() {
            let dir = tempfile::tempdir().unwrap();
            let (pays, mine_text) = address(1);
            let (own, own_works) = counting(pays, 0).await;
            let (remote, remote_works) = counting_at(pays, 0, 500).await;
            let (_node, view) = own_node(&own, NodeState::Synced);
            let run = start(Some(view), remote, mine_text, dir.path());
            until("mining on the own node", || own_works.load(Ordering::SeqCst) >= 1).await;
            until("left for the remote node, which is far ahead", || remote_works.load(Ordering::SeqCst) >= 1).await;
            assert!(run.on_remote.load(Ordering::SeqCst));
            end(run).await;
        }

        #[tokio::test]
        async fn an_own_node_that_never_started_leaves_the_remote_node() {
            let dir = tempfile::tempdir().unwrap();
            let (pays, mine_text) = address(1);
            let (remote, remote_works) = counting(pays, 0).await;
            let run = start(None, remote, mine_text, dir.path());
            until("mining on the remote node", || remote_works.load(Ordering::SeqCst) >= 1).await;
            assert!(run.on_remote.load(Ordering::SeqCst));
            end(run).await;
        }

        #[tokio::test]
        async fn a_lost_remote_node_is_replaced_by_the_next_one() {
            let dir = tempfile::tempdir().unwrap();
            let (pays, mine_text) = address(1);
            let (second, second_works) = counting(pays, 0).await;
            let (_node, view) = own_node("http://127.0.0.1:1", NodeState::Syncing);
            let run = start(Some(view), format!("http://127.0.0.1:1,{second}"), mine_text, dir.path());
            until("mining on the second remote node", || second_works.load(Ordering::SeqCst) >= 1).await;
            end(run).await;
        }

        #[tokio::test]
        async fn a_remote_node_on_another_chain_is_never_mined_on() {
            let dir = tempfile::tempdir().unwrap();
            let (pays, mine_text) = address(1);
            let (own, own_works) = counting(pays, 0).await;
            let (remote, remote_works) = counting(pays, 7).await;
            let (node, view) = own_node(&own, NodeState::Syncing);
            let run = start(Some(view), remote, mine_text, dir.path());
            tokio::time::sleep(Duration::from_secs(3)).await;
            assert_eq!(remote_works.load(Ordering::SeqCst), 0);
            assert!(!run.task.is_finished(), "it waits for its own node");
            node.send(figures(NodeState::Synced)).unwrap();
            until("mining on the own node", || own_works.load(Ordering::SeqCst) >= 1).await;
            assert_eq!(remote_works.load(Ordering::SeqCst), 0);
            end(run).await;
        }

        #[tokio::test]
        async fn a_remote_node_that_does_not_answer_is_waited_out() {
            let dir = tempfile::tempdir().unwrap();
            let (pays, mine_text) = address(1);
            let (own, own_works) = counting(pays, 0).await;
            let (node, view) = own_node(&own, NodeState::NoPeers);
            let run = start(Some(view), "http://127.0.0.1:1".into(), mine_text, dir.path());
            tokio::time::sleep(Duration::from_secs(3)).await;
            assert!(!run.task.is_finished(), "the own node will be ready: an absent remote node does not end mining");
            node.send(figures(NodeState::Synced)).unwrap();
            until("mining on the own node", || own_works.load(Ordering::SeqCst) >= 1).await;
            end(run).await;
        }

        #[tokio::test]
        async fn a_remote_node_that_pays_someone_else_is_refused() {
            let dir = tempfile::tempdir().unwrap();
            let (_, mine_text) = address(1);
            let (other, _) = address(2);
            let (remote, _) = counting(other, 0).await;
            let (_node, view) = own_node("http://127.0.0.1:1", NodeState::Syncing);
            let run = start(Some(view), remote, mine_text, dir.path());
            let out = tokio::time::timeout(Duration::from_secs(25), run.task).await.expect("it refuses").unwrap();
            assert!(out.unwrap_err().downcast_ref::<TemplateRefused>().is_some());
        }
    }
}

#[cfg(test)]
mod golden_tests {
    use super::*;
    use swanomaly_tsf::{EngineResult, SimError};

    /// An engine that answers every seed with the same digest: it matches no golden vector.
    struct Wrong((u32, u32));

    impl Engine for Wrong {
        fn table(&self) -> (u32, u32) {
            self.0
        }
        fn run_batch(&mut self, seeds: &[[u8; 32]], _: i64, out: &mut [EngineResult]) -> Result<(), SimError> {
            for (o, _) in out.iter_mut().zip(seeds) {
                *o = EngineResult { trace_digest: [0xAB; 32], ..EngineResult::default() };
            }
            Ok(())
        }
    }

    /// Review 2026-12-19, L-5: a table whose golden check cannot run is not mined.
    #[test]
    fn an_engine_for_a_table_without_golden_vectors_does_not_mine() {
        assert!(!golden_check(&mut Wrong((9_999, 1)), (9_999, 1)).unwrap());
    }

    #[test]
    fn an_engine_that_diverges_on_a_launch_table_does_not_mine() {
        for key in [(1003, 2), (1004, 1), (9001, 2), (8006, 1), (9004, 1), (15001, 2), (23012, 2), (1011, 1)] {
            assert!(!golden_check(&mut Wrong(key), key).unwrap(), "table {key:?}");
        }
    }
}

#[cfg(test)]
mod link_tests {
    use super::*;
    use swanomaly_rpc::grpc::pb::node_client::NodeClient;

    /// A TCP server that accepts connections and never answers: a node behind a dead NAT entry.
    async fn silent_server() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });
        url
    }

    /// Review 2026-12-19, M-2: a node that never answers must end a call with an error, not hold the miner for ever.
    #[tokio::test]
    async fn a_silent_node_ends_a_call_with_an_error() {
        let url = silent_server().await;
        let quick = LinkTimeouts {
            connect: Duration::from_secs(1),
            request: Duration::from_secs(2),
            ..LinkTimeouts::default()
        };
        let call = async {
            let channel = connect_channel_with(&url, &quick).await?;
            NodeClient::new(channel).get_network_info(pb::Empty {}).await?;
            anyhow::Ok(())
        };
        let outcome = tokio::time::timeout(Duration::from_secs(8), call).await;
        assert!(matches!(outcome, Ok(Err(_))), "the call must fail by itself: {outcome:?}");
    }

    #[test]
    fn a_link_that_delivers_no_work_for_five_minutes_is_dropped() {
        assert!(!link_looks_dead(Duration::from_secs(299)));
        assert!(link_looks_dead(Duration::from_secs(300)));
        // The warning comes first (after one minute); only the five minutes end the miner.
        let mut warned = Instant::now();
        assert!(check_idle(Instant::now(), &mut warned).is_ok());
    }

    #[test]
    fn the_default_timeouts_are_all_set() {
        let t = LinkTimeouts::default();
        for d in [t.connect, t.request, t.keep_alive_interval, t.keep_alive_timeout, t.tcp_keepalive] {
            assert!(d >= Duration::from_secs(1) && d <= Duration::from_secs(120), "{d:?}");
        }
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    /// The CPU and two cards count apart: a rate for each device that mines the table, and their sum.
    #[test]
    fn every_card_the_driver_lists_is_found() {
        assert_eq!(parse_cards("0\r\n1\r\n2\r\n"), [0, 1, 2]);
        assert_eq!(parse_cards(" 0\n\n"), [0]);
        assert_eq!(parse_cards("NVIDIA-SMI has failed\n"), [] as [u32; 0]);
    }

    #[test]
    fn automatic_keeps_the_fastest_measure() {
        assert_eq!(fastest(100, 1_000, 1_200), Fastest::Both);
        assert_eq!(fastest(100, 1_000, 1_040), Fastest::Cards, "not a clear gain");
        assert_eq!(fastest(100, 1_000, 700), Fastest::Cards, "the two compete: the cards alone");
        assert_eq!(fastest(900, 100, 700), Fastest::Cpu);
    }

    #[test]
    fn each_further_card_loads_its_own_copy_of_the_engine() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("engine.so");
        std::fs::write(&path, b"engine").unwrap();
        assert_eq!(instance_of(&path, 0).unwrap(), path);
        let second = instance_of(&path, 1).unwrap();
        assert_ne!(second, path);
        std::fs::write(&second, b"planted").unwrap();
        assert_eq!(std::fs::read(instance_of(&path, 1).unwrap()).unwrap(), b"engine");
    }

    #[test]
    fn each_device_has_its_rate_and_the_total_is_their_sum() {
        let cell = StatusCell::default();
        update(&cell, |st| {
            st.table = Some((8006, 1));
            st.mining_table = true;
            st.device_rates =
                ["cpu", "gpu0", "gpu2"].map(|d| DeviceRate { device: d.into(), attempts_per_second: 0 }).to_vec();
        });
        let devices = Meters::new(&[0, 2]);
        let kept = std::sync::atomic::AtomicU64::new(0);
        let mut reporter = Reporter::new();
        reporter.tick(&devices, &kept, &kept, &TurnedAway::default(), 0, &cell);
        std::thread::sleep(Duration::from_millis(20));
        for (device, attempts) in [(Device::Cpu, 100), (Device::Gpu(0), 1_000), (Device::Gpu(2), 2_000)] {
            devices.of(device).attempts.store(attempts, Ordering::Relaxed);
        }
        reporter.tick(&devices, &kept, &kept, &TurnedAway::default(), 0, &cell);
        let st = cell.lock().unwrap().clone();
        let rates: Vec<u64> = st.device_rates.iter().map(|r| r.attempts_per_second).collect();
        assert!(rates[0] > 0 && rates[1] > rates[0] && rates[2] > rates[1], "{rates:?}");
        assert_eq!(st.attempts_per_second, rates.iter().sum::<u64>());
        assert_eq!(st.attempts, 3_100);
    }

    #[test]
    fn a_new_connection_keeps_the_figures_of_the_run() {
        let cell = StatusCell::default();
        update(&cell, |st| {
            st.attempts = 1_000;
            st.shares = 4;
            st.network = Some("devnet".into());
            st.error = Some("transport error".into());
        });
        record_block(&cell, 9, &Hash::default());
        update(&cell, |st| *st = st.between_connections());
        // The new connection counts from zero; the status goes on from where the run was.
        let devices = Meters::new(&[]);
        let stats = devices.of(Device::Cpu);
        stats.attempts.store(50, Ordering::Relaxed);
        stats.shares.store(1, Ordering::Relaxed);
        let kept = std::sync::atomic::AtomicU64::new(0);
        let mut reporter = Reporter::new();
        reporter.tick(&devices, &kept, &kept, &TurnedAway::default(), 0, &cell);
        stats.attempts.store(80, Ordering::Relaxed);
        reporter.tick(&devices, &kept, &kept, &TurnedAway::default(), 0, &cell);
        record_block(&cell, 12, &Hash::default());
        let st = cell.lock().unwrap().clone();
        assert_eq!((st.attempts, st.shares, st.blocks, st.last_block_height), (1_080, 5, 2, Some(12)));
        assert_eq!((st.running, st.network, st.error), (true, None, None));
    }

    #[test]
    fn a_batch_of_ten_seconds_gives_a_steady_rate_and_not_zero_between_batches() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let slow = Some((3, 1));
        let mut meter = RateMeter::new(start);
        // Read every second; a batch of 2,000 attempts ends every ten seconds.
        for s in 1..=40 {
            let rate = meter.rate(at(s), (s - 1) / 10 * 2_000, slow);
            assert_eq!(rate, if s >= 11 { 200 } else { 0 }, "at {s} s");
        }
        // A card that stops finishing batches does not keep its last figure forever.
        assert_eq!(meter.rate(at(150), 6_000, slow), 200);
        assert_eq!(meter.rate(at(151), 6_000, slow), 0);
        // Another table starts its own measure; a table with no engine has none.
        assert_eq!(meter.rate(at(152), 6_000, Some((7, 1))), 0);
        for s in 153..=170 {
            assert_eq!(meter.rate(at(s), 6_000 + (s - 152) * 500, Some((7, 1))), 500, "at {s} s");
        }
        assert_eq!(meter.rate(at(171), 16_000, None), 0);
    }
}
