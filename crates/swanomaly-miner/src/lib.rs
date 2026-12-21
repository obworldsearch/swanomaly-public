//! # swanomaly-miner
//!
//! Swanomaly Miner (§12.1), used by the command line and the desktop app (§17.3). It subscribes to work from a node over gRPC (Swanomaly Work
//! Protocol, §12.2) and runs the drawn table's engine on every core with nonces from the OS CSPRNG. A winning attempt is public from the
//! start (ADR 0139): a share goes to the node as soon as it is found, a block is published with its nonce in the header, and every node
//! replays what it receives. There is no committee, no gateway and nothing to seal.

pub mod config;
mod packages;

use std::collections::BTreeMap;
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
    /// Mine on this GPU (0-based CUDA index) with the package's CUDA engine; the CPU engine is the fallback when the package has none, there is no driver, or the
    /// startup self-test of the device fails. `None` mines on the CPU only.
    pub gpu: Option<u32>,
    /// With `gpu`: mine on the GPU only. A table whose package has no usable CUDA engine for this host is then not mined at all (its
    /// blocks are left to other miners) instead of falling back to the CPU, and the CPU never mines. Ignored without `gpu`.
    pub gpu_only: bool,
    /// Pool address. When set the miner works for that pool: it refuses any template that does not pay exactly this address, sends the
    /// header `x-swanomaly-worker: <payout>` on every call, and sends pool shares through `Pool.SubmitPoolShare`. `payout` is then the address
    /// the pool pays the miner's part to. `None` mines solo: the template must pay `payout`.
    pub pool: Option<String>,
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

fn work_from(reply: &pb::TemplateReply) -> anyhow::Result<Work> {
    let template: Template = borsh::from_slice(&reply.template).context("template does not decode")?;
    let template_hash = template.hash()?;
    ensure!(reply.template_hash == template_hash, "template hash does not match the template");
    Ok(Work {
        template,
        template_hash,
        transactions: borsh::from_slice(&reply.transactions).context("transactions do not decode")?,
        share_payouts: borsh::from_slice(&reply.share_payouts).context("share payouts do not decode")?,
    })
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
    /// The CUDA engine of a verified package on one GPU; one worker, with the attempts per batch sized for about a third of a second of device time.
    Gpu(Arc<Mutex<NativeEngine>>, usize),
}

/// Where workers hand over winning attempts: blocks, and the shares that every node replays.
#[derive(Clone)]
struct Sinks {
    blocks: UnboundedSender<Found>,
    shares: UnboundedSender<Found>,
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
) {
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
            tracing::error!(error = %e, "engine failed");
            stop.store(true, Ordering::Relaxed);
        }
    }
}

fn start_job(
    work: Work,
    choice: &Choice,
    threads: usize,
    batch: usize,
    stats: &Arc<Stats>,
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
                    Box::new(move || run_worker(&work, engine.as_mut(), batch, &stop, &stats, &sinks, pool_bits)),
                );
            }
        }
        Choice::Gpu(engine, gpu_batch) => {
            let (engine, work, stop, stats, sinks, gpu_batch) = (
                Arc::clone(engine),
                Arc::clone(&work),
                Arc::clone(&stop),
                Arc::clone(stats),
                sinks.clone(),
                *gpu_batch,
            );
            spawn(
                "swanomaly-gpu".into(),
                Box::new(move || {
                    if let Ok(mut guard) = engine.lock() {
                        run_worker(&work, &mut *guard, gpu_batch, &stop, &stats, &sinks, pool_bits);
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
    device: u32,
    threads: usize,
) -> anyhow::Result<Option<(Choice, u128)>> {
    let Some((name, path)) = packages.engine_file(package, true)? else { return Ok(None) };
    let mut engine = NativeEngine::load(&path, key.0, key.1, device + 1, rarity_bits)?;
    // The cores that re-check every hit of the card stay within the thread setting (an older engine ignores it).
    engine.set_threads(threads);
    if !golden_check(&mut engine, key)? {
        anyhow::bail!("the GPU engine does not reproduce the golden vectors");
    }
    let rate = engine_rate(&mut engine, Probe { start: 256, enough: 8_192, max: 262_144 }, rarity_bits)?;
    let batch = usize::try_from(rate * GPU_BATCH_MILLIS / 1_000).unwrap_or(2_048).clamp(2_048, 1 << 20);
    tracing::info!(table = key.0, version = key.1, engine = %name, device, attempts_per_s = %rate, batch, "engine loaded from package on the GPU");
    Ok(Some((Choice::Gpu(Arc::new(Mutex::new(engine)), batch), rate)))
}

/// The part of the settings that decides which engine a table is mined with.
#[derive(Clone, Copy)]
struct EngineSettings {
    builtin: bool,
    gpu: Option<u32>,
    gpu_only: bool,
    threads: usize,
}

impl EngineSettings {
    fn of(s: &Settings) -> EngineSettings {
        EngineSettings { builtin: s.builtin, gpu: s.gpu, gpu_only: s.gpu_only, threads: s.threads }
    }
}

/// Picks the engine of a table: a verified package first, then the built-in reference engine.
async fn choose_engine(
    node: &mut NodeConn,
    packages: &Arc<Packages>,
    key: (u32, u32),
    rarity_bits: i64,
    es: EngineSettings,
) -> anyhow::Result<Option<Choice>> {
    let (builtin, gpu, threads) = (es.builtin, es.gpu, es.threads);
    let gpu_only = es.gpu_only && gpu.is_some();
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
    tokio::task::spawn_blocking(move || -> anyhow::Result<Option<Choice>> {
        if let Some(package) = packages.resolve(key, package_hash)? {
            if let Some(device) = gpu {
                match gpu_engine(&packages, &package, key, rarity_bits, device, threads) {
                    Ok(Some((choice, gpu_rate))) => {
                        // A card is not always faster than the cores (a table with a big state per attempt may not suit it): the faster engine mines.
                        // Not when the user asked for the GPU alone.
                        if gpu_only {
                            tracing::info!(table = key.0, "mining on the GPU (processor mining is turned off)");
                            return Ok(Some(choice));
                        }
                        if let Some((cpu_name, cpu_path)) = packages.engine_file(&package, false)? {
                            let mut cpu = NativeEngine::load(&cpu_path, key.0, key.1, 0, rarity_bits)?;
                            cpu.set_threads(threads);
                            if golden_check(&mut cpu, key)? {
                                let cpu_rate = engine_rate(&mut cpu, Probe { start: 64, enough: 64, max: 16_384 }, rarity_bits)?;
                                tracing::info!(table = key.0, engine = %cpu_name, attempts_per_s = %cpu_rate, gpu_attempts_per_s = %gpu_rate, "CPU engine rate measured against the GPU engine");
                                if cpu_rate >= gpu_rate {
                                    tracing::info!(table = key.0, "the CPU engine is faster than the GPU engine for this table; mining on the CPU");
                                    return Ok(Some(Choice::Native(Arc::new(Mutex::new(cpu)))));
                                }
                            }
                        }
                        tracing::info!(table = key.0, "mining on the GPU");
                        return Ok(Some(choice));
                    }
                    Ok(None) if gpu_only => {
                        tracing::warn!(table = key.0, "the package has no CUDA engine for this host and processor mining is turned off: this table is not mined");
                        return Ok(None);
                    }
                    Err(e) if gpu_only => {
                        tracing::warn!(table = key.0, error = %e, "the GPU engine is not usable and processor mining is turned off: this table is not mined");
                        return Ok(None);
                    }
                    Ok(None) => tracing::warn!(table = key.0, "the package has no CUDA engine for this host; mining on the CPU"),
                    Err(e) => tracing::warn!(table = key.0, error = %e, "the GPU engine is not usable; mining on the CPU"),
                }
            }
            if let Some((name, path)) = packages.engine_file(&package, false)? {
                let mut engine = NativeEngine::load(&path, key.0, key.1, 0, rarity_bits)?;
                // `--threads` caps the cores of the engine too, not only the size of its batches (an older engine ignores it).
                if !engine.set_threads(threads) {
                    tracing::warn!(table = key.0, "this engine library is older than the thread setting: it uses every core");
                }
                tracing::info!(table = key.0, engine = %name, "engine loaded from package");
                if golden_check(&mut engine, key)? {
                    return Ok(Some(Choice::Native(Arc::new(Mutex::new(engine)))));
                }
                return Ok(None);
            }
            tracing::warn!(table = key.0, "the package has no engine for this host");
        }
        if !builtin || gpu_only {
            return Ok(None);
        }
        match engine_for(key.0, key.1) {
            Ok(mut engine) => Ok(golden_check(engine.as_mut(), key)?.then_some(Choice::BuiltIn)),
            Err(MinerError::NoEngine(..)) => Ok(None),
            Err(e) => Err(e.into()),
        }
    })
    .await?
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

/// Sends a share in the background and counts it once the node (or the pool) has replayed and kept it. A share the node or the pool
/// refuses is counted and logged at warn level (review 2026-12-19, L-5): a refusal is the only sign of an engine that diverges.
fn send_share(
    route: &ShareRoute,
    share: &Found,
    verified: &Arc<std::sync::atomic::AtomicU64>,
    refused: &Arc<std::sync::atomic::AtomicU64>,
) {
    let Ok(raw) = encode(&share_of(&share.work, &share.winning)) else { return };
    let (route, verified, refused) = (route.clone(), Arc::clone(verified), Arc::clone(refused));
    tokio::spawn(async move {
        let reply = match route {
            ShareRoute::Node(mut node) => node.submit_share(pb::RawRequest { raw }).await,
            ShareRoute::Pool(mut pool) => pool.submit_pool_share(pb::RawRequest { raw }).await,
        };
        match reply {
            Ok(r) if share_counted(&r.get_ref().status) => {
                verified.fetch_add(1, Ordering::Relaxed);
            }
            // Stale, already known and round-full shares are normal at a template switch: info, not a fault.
            Ok(r) => tracing::info!(status = %r.get_ref().status, "share not kept"),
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
) {
    if limiter.allow(Instant::now()) {
        send_share(route, share, verified, refused);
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
    /// Whether an engine mines the current table (false: left to other miners).
    pub mining_table: bool,
    /// Attempts per second over the last second.
    pub attempts_per_second: u64,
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

/// Shared status of a running miner.
pub type StatusCell = Arc<Mutex<MinerStatus>>;

/// Rates for the status every second and for the log every ten.
struct Reporter {
    ticks: u64,
    last_attempts: u64,
    last_report: Instant,
}

impl Reporter {
    fn tick(
        &mut self,
        stats: &Stats,
        shares_verified: &std::sync::atomic::AtomicU64,
        shares_refused: &std::sync::atomic::AtomicU64,
        blocks: u64,
        cell: &StatusCell,
    ) {
        let attempts = stats.attempts.load(Ordering::Relaxed);
        let elapsed = self.last_report.elapsed().as_millis().max(1);
        let rate = u128::from(attempts - self.last_attempts) * 1000 / elapsed;
        (self.last_attempts, self.last_report) = (attempts, Instant::now());
        let per_s = u64::try_from(rate).unwrap_or(u64::MAX);
        let shares = stats.shares.load(Ordering::Relaxed);
        let verified = shares_verified.load(Ordering::Relaxed);
        update(cell, |st| {
            st.attempts_per_second = per_s;
            st.attempts = attempts;
            st.shares = shares;
            st.shares_verified = verified;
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
                blocks,
                "stats"
            );
        }
    }
}

/// Records a published block in the status, for the desktop app's seal stamp (ADR 0046).
fn record_block(cell: &StatusCell, published: u64, height: u64, hash: &Hash) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    update(cell, |st| {
        st.blocks = published;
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
    update(&status, |st| *st = MinerStatus { running: true, ..MinerStatus::default() });
    let result = mine_inner(s, shutdown, &status).await;
    update(&status, |st| {
        st.running = false;
        st.attempts_per_second = 0;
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
type ChoiceDone = ((u32, u32), anyhow::Result<Option<Choice>>);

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
) {
    let (done, mut node, packages) = (done.clone(), node.clone(), Arc::clone(packages));
    tokio::spawn(async move {
        let result = choose_engine(&mut node, &packages, key, rarity_bits, es).await;
        let _ = done.send((key, result));
    });
}

/// The engine of each table this miner has met, the choice in progress, and the latest work that waits for it (review 2026-12-19, M-1).
struct Engines {
    chosen: BTreeMap<(u32, u32), Option<Choice>>,
    choosing: Option<(u32, u32)>,
    waiting: Option<Work>,
    done: UnboundedSender<ChoiceDone>,
    settings: EngineSettings,
}

impl Engines {
    fn table_of(work: &Work) -> (u32, u32) {
        (work.template.table_id, work.template.table_version)
    }

    fn start(&mut self, key: (u32, u32), rarity_bits: i64, node: &NodeConn, packages: &Arc<Packages>) {
        self.choosing = Some(key);
        spawn_choice(&self.done, node, packages, key, rarity_bits, self.settings);
    }

    /// A new template. Returns the work when the engine of its table is known; otherwise the work waits here (only the latest one) and the
    /// choice is started, unless one is already under way.
    fn on_work(&mut self, work: Work, node: &NodeConn, packages: &Arc<Packages>, cell: &StatusCell) -> Option<Work> {
        let key = Self::table_of(&work);
        if self.chosen.contains_key(&key) {
            return Some(work);
        }
        update(cell, |st| {
            st.height = Some(work.template.height);
            st.table = Some(key);
            st.difficulty_bits = Some(work.template.difficulty_bits);
            st.mining_table = false;
        });
        if self.choosing.is_none() {
            self.start(key, work.template.rarity_bits, node, packages);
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
        self.start(wanted, work.template.rarity_bits, node, packages);
        self.waiting = Some(work);
        Ok(None)
    }
}

/// Starts the workers on `work` with the engine remembered for its table, and updates the status. `None` when no engine mines the table.
fn begin_work(
    work: Work,
    choices: &BTreeMap<(u32, u32), Option<Choice>>,
    cell: &StatusCell,
    s: &Settings,
    stats: &Arc<Stats>,
    sinks: &Sinks,
    pool_bits: Option<u32>,
) -> anyhow::Result<Option<Job>> {
    let key = (work.template.table_id, work.template.table_version);
    update(cell, |st| {
        st.height = Some(work.template.height);
        st.table = Some(key);
        st.difficulty_bits = Some(work.template.difficulty_bits);
        st.mining_table = matches!(choices.get(&key), Some(Some(_)));
    });
    let Some(Some(choice)) = choices.get(&key) else {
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
    Ok(Some(start_job(work, choice, s.threads, s.batch, stats, sinks, pool_bits)?))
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
            record_block(cell, *published, height, &hash);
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

    let packages =
        Arc::new(Packages::new(s.cache.clone(), s.sources.clone(), s.local_packages.clone(), s.release_key, network));
    let _cancel_downloads = CancelOnDrop(packages.cancel_flag());
    let engine_settings = EngineSettings::of(&s);
    let mut stream = node.subscribe_work(pb::TemplateRequest { miner: pays.clone() }).await?.into_inner();
    tracing::info!("connected to the work stream: waiting for the node's first block template");
    let mut last_work = Instant::now();
    let mut idle_warned = Instant::now();
    let stats = Arc::new(Stats::default());
    let (found_tx, mut found_rx) = unbounded_channel::<Found>();
    let (share_tx, mut share_rx) = unbounded_channel::<Found>();
    // Blocks go out from their own tasks (they may wait and try again); the answers come back here.
    let (done_tx, mut done_rx) = unbounded_channel::<anyhow::Result<(u64, Hash, String)>>();
    let mut share_limiter = ShareLimiter::new(Instant::now());
    let sinks = Sinks { blocks: found_tx, shares: share_tx };
    let shares_verified = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let shares_refused = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let mut job: Option<Job> = None;
    // The engine of a table is chosen on its own task; the latest work waits for it.
    let (choice_tx, mut choice_rx) = unbounded_channel::<ChoiceDone>();
    let mut engines =
        Engines { chosen: BTreeMap::new(), choosing: None, waiting: None, done: choice_tx, settings: engine_settings };
    let mut published = 0u64;
    // The status follows every second; the log line every ten.
    let mut report = tokio::time::interval(Duration::from_secs(1));
    let mut reporter = Reporter { ticks: 0, last_attempts: 0, last_report: Instant::now() };
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            message = stream.message() => {
                let Some(reply) = message? else { bail!("the node closed the work stream") };
                let work = work_from(&reply)?;
                last_work = Instant::now();
                // Safety rule: never work for an address other than the one this miner is set up for (its own, or its pool's).
                check_template_pays(&work.template.miner, network, &pays, pool_bits.is_some())?;
                if job.as_ref().is_some_and(|j| j.template_hash == work.template_hash) {
                    continue;
                }
                job = None;
                if let Some(work) = engines.on_work(work, &node, &packages, cell) {
                    job = begin_work(work, &engines.chosen, cell, &s, &stats, &sinks, pool_bits)?;
                }
            }
            Some(answer) = choice_rx.recv() => {
                if let Some(work) = engines.on_choice(answer, &node, &packages)? {
                    job = begin_work(work, &engines.chosen, cell, &s, &stats, &sinks, pool_bits)?;
                }
            }
            Some(share) = share_rx.recv() => offer_share(&mut share_limiter, &route, &share, &shares_verified, &shares_refused),
            Some(found) = found_rx.recv() => spawn_publish(&node, &done_tx, found),
            Some(result) = done_rx.recv() => {
                if block_result(result, cell, &mut published, s.blocks) {
                    break;
                }
            }
            _ = report.tick() => {
                reporter.tick(&stats, &shares_verified, &shares_refused, published, cell);
                check_idle(last_work, &mut idle_warned)?;
            }
            () = &mut shutdown => break,
        }
    }
    drop(job);
    tracing::info!(published, attempts = stats.attempts.load(Ordering::Relaxed), "stopped");
    Ok(())
}

#[cfg(test)]
mod send_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NONE: [Duration; 3] = [Duration::ZERO; 3];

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
            let template = Template {
                version: 1,
                chain_id: NET.chain_id(),
                height: 1,
                prev_hash: [0; 32],
                timestamp: 0,
                table_id: 1011,
                table_version: 1,
                difficulty_bits: 14 * 65_536,
                rarity_bits: 8 * 65_536,
                flags: 0,
                tx_root: [0; 32],
                share_root: [0; 32],
                state_root: [0; 32],
                miner: self.pays,
            };
            let reply = pb::TemplateReply {
                height: 1,
                table_id: 1011,
                table_version: 1,
                difficulty_bits: template.difficulty_bits,
                rarity_bits: template.rarity_bits,
                hash_bits: 6 * 65_536,
                template_hash: template.hash().unwrap().to_vec(),
                template: encode(&template).unwrap(),
                transactions: borsh::to_vec(&Vec::<swanomaly_primitives::transaction::SignedTransaction>::new())
                    .unwrap(),
                share_payouts: borsh::to_vec(&Vec::<swanomaly_primitives::block::ShareLeaf>::new()).unwrap(),
            };
            let stream = futures::stream::iter([Ok(reply)]).chain(futures::stream::pending());
            Ok(Response::new(Box::pin(stream)))
        }
        async fn submit_block(&self, _: Request<pb::RawRequest>) -> Result<Response<pb::SubmitReply>, Status> {
            no()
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
                genesis_hash: vec![0; 32],
                height: 0,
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
        let node = NodeServer::new(Fake { pays, pool: String::new() });
        let mut server = tonic::transport::Server::builder();
        if let Some(pool) = pool {
            let router = server.add_service(node).add_service(PoolServer::new(Fake { pays, pool }));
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
            gpu: None,
            gpu_only: false,
            pool,
        }
    }

    async fn run(s: Settings) -> anyhow::Error {
        let status = Arc::new(Mutex::new(MinerStatus::default()));
        let out = tokio::time::timeout(Duration::from_secs(30), mine(s, std::future::pending(), status)).await;
        out.expect("the miner must refuse before the timeout").unwrap_err()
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
            .subscribe_work(pb::TemplateRequest { miner: String::new() })
            .await
            .unwrap()
            .into_inner();
        assert!(stream.message().await.unwrap().is_some(), "the first template");
        // Three request timeouts of silence: the stream is still open and quiet (an error here would be a cut stream).
        let quiet = tokio::time::timeout(Duration::from_secs(3), stream.message()).await;
        assert!(quiet.is_err(), "the stream must stay open: {quiet:?}");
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
