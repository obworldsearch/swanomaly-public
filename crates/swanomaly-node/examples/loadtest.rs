//! Load test of one devnet node (mainnet blocker W2).
//!
//! Two processes, so that the node's thread count and CPU are its own:
//!
//! * `node`: one devnet node (the real `Shared` backend, the real gRPC and JSON-RPC servers, the real model trainer, the real template
//!   cache) whose attempt replay is a stand-in engine that costs a fixed amount of CPU per distinct attempt (`--replay-micros`, 10 ms by
//!   default, the cost measured for a share on 2026-12-15) and always wins. A producer finds a block every `--block-every` seconds through
//!   the same code path the devnet uses. A probe thread asks for the tip header every 25 ms: how long that trivial call waits for the
//!   node lock is the lock-hold time other callers inflict. The log lines of the node about slow operations (more than 300 ms) are
//!   counted.
//! * `clients`: N simulated miners, each with its own payout address, a work stream (`SubscribeWork`), a share submission loop (shares
//!   found with the same stand-in), a periodic `GetTemplate`, and JSON-RPC reads (`get_network_info`, `get_header`,
//!   `get_table_registry`, `get_difficulty`, `get_draw`). Per call kind it prints the latency percentiles and the calls slower than
//!   300 ms; `--ips one` sends everything from one source address (what the node sees behind the reverse proxy), `--ips distinct` gives
//!   each client its own loopback address (Linux: all of 127.0.0.0/8 is local).
//!
//! `tools/loadtest/run.sh` runs both. Nothing here touches consensus; the example is devnet only and never part of a release.

#![allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::needless_pass_by_value,
    clippy::unused_async,
    clippy::map_unwrap_or,
    clippy::collapsible_if,
    reason = "a measurement tool for the devnet, never part of a release"
)]

use std::collections::HashMap;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use swanomaly_consensus::lottery::{attempt_seed, ticket, ticket_wins_share, trace_digest};
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_node::devnet::DevnetKeys;
use swanomaly_node::replay::MemoReplay;
use swanomaly_node::service::{Node, Shared, produce_block_unless};
use swanomaly_primitives::block::{ShareLeaf, Template};
use swanomaly_primitives::hash::{Hash, encode, tagged_hash};
use swanomaly_primitives::{Address, Network};
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_client::NodeClient;
use swanomaly_rpc::{Backend, BlockId, RpcConfig};
use swanomaly_state::genesis;
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};

/// The call time above which the W2 pass line counts a call as slow.
const SLOW_MS: u64 = 300;

#[derive(Parser)]
#[command(about = "Load test of one devnet node: `node` and `clients` (see tools/loadtest/run.sh)")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// One devnet node with a stand-in engine, a block producer and a lock probe.
    Node {
        /// Data directory (a fresh one).
        #[arg(long)]
        data_dir: PathBuf,
        /// gRPC listen address.
        #[arg(long, default_value = "127.0.0.1:29546")]
        grpc: SocketAddr,
        /// JSON-RPC listen address.
        #[arg(long, default_value = "127.0.0.1:29545")]
        rpc: SocketAddr,
        /// Seconds the node runs before it prints its summary and exits.
        #[arg(long, default_value_t = 90)]
        run_for: u64,
        /// Seconds between two blocks.
        #[arg(long, default_value_t = 10)]
        block_every: u64,
        /// CPU the stand-in engine spends on each distinct attempt, microseconds.
        #[arg(long, default_value_t = 10_000)]
        replay_micros: u64,
        /// File that receives `<height> <unix ms>` for every block found.
        #[arg(long)]
        tips_file: Option<PathBuf>,
    },
    /// N simulated miners and readers against a running `node`.
    Clients {
        /// gRPC endpoint.
        #[arg(long, default_value = "http://127.0.0.1:29546")]
        grpc_url: String,
        /// JSON-RPC address.
        #[arg(long, default_value = "127.0.0.1:29545")]
        rpc: SocketAddr,
        /// Number of simulated miners.
        #[arg(long)]
        clients: u32,
        /// Seconds measured after the ramp-up.
        #[arg(long, default_value_t = 60)]
        seconds: u64,
        /// `one`: every client comes from 127.0.0.1 (the node behind a proxy); `distinct`: each client has its own loopback address.
        #[arg(long, default_value = "distinct")]
        ips: String,
        /// Milliseconds between two shares of a client (jittered).
        #[arg(long, default_value_t = 2_000)]
        share_interval_ms: u64,
        /// Milliseconds between two JSON-RPC reads of a client (jittered).
        #[arg(long, default_value_t = 5_000)]
        read_interval_ms: u64,
        /// Milliseconds between two `GetTemplate` calls of a client (jittered).
        #[arg(long, default_value_t = 10_000)]
        poll_interval_ms: u64,
        /// The tips file of the node, to measure how late each client gets the work of a new block.
        #[arg(long)]
        tips_file: Option<PathBuf>,
    },
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn percentile(sorted: &[u64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted.get(rank).copied().unwrap_or(0) as f64 / 1000.0
}

/// Summary of microsecond samples, in milliseconds.
fn summary(samples: &[u64]) -> Value {
    let mut v = samples.to_vec();
    v.sort_unstable();
    json!({
        "n": v.len(),
        "p50_ms": percentile(&v, 0.50),
        "p95_ms": percentile(&v, 0.95),
        "p99_ms": percentile(&v, 0.99),
        "max_ms": v.last().copied().unwrap_or(0) as f64 / 1000.0,
        "over_300ms": v.iter().filter(|us| **us > SLOW_MS * 1000).count(),
    })
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Node side
// ---------------------------------------------------------------------------------------------------------------------------------

/// The stand-in engine: every attempt wins, and costs `spin` of CPU (a real simulation is about 10 ms).
struct StandIn {
    spin: Duration,
}

impl AttemptReplay for StandIn {
    fn replay(&self, _table: u32, _version: u32, seed: &Hash, _rarity_bits: i64) -> Result<Replayed, ReplayError> {
        let started = Instant::now();
        let mut x = *seed;
        while started.elapsed() < self.spin {
            x = tagged_hash("loadtest/spin", &x);
        }
        std::hint::black_box(x);
        Ok(Replayed { trace_digest: trace_digest(seed), wins_block: true, wins_share: true })
    }
}

/// Counts what the node says about slow operations (its own `tracing` warnings, thresholds of 300 ms in the node code).
#[derive(Default)]
struct LogCounts {
    block_lock_wait: AtomicU64,
    share_lock_wait: AtomicU64,
    slow_template: AtomicU64,
    slow_block: AtomicU64,
    slow_share_replay: AtomicU64,
    slow_attempt_replay: AtomicU64,
    other_warnings: AtomicU64,
    longest_ms: AtomicU64,
    total_ms: AtomicU64,
}

#[derive(Clone, Default)]
struct LogSink(Arc<LogCounts>);

impl LogSink {
    fn scan(&self, line: &str) {
        let c = &self.0;
        let counter = if line.contains("a share waited for the node lock") {
            &c.share_lock_wait
        } else if line.contains("waited for the node lock") {
            &c.block_lock_wait
        } else if line.contains("slow template build") {
            &c.slow_template
        } else if line.contains("slow block acceptance") {
            &c.slow_block
        } else if line.contains("slow share replay") {
            &c.slow_share_replay
        } else if line.contains("slow attempt replay") {
            &c.slow_attempt_replay
        } else if line.contains("WARN") {
            &c.other_warnings
        } else {
            return;
        };
        counter.fetch_add(1, Ordering::Relaxed);
        for key in ["waited_ms=", "held_ms=", "replay_ms=", "took_ms="] {
            if let Some(i) = line.find(key) {
                let digits: String = line[i + key.len()..].chars().take_while(char::is_ascii_digit).collect();
                if let Ok(ms) = digits.parse::<u64>() {
                    c.longest_ms.fetch_max(ms, Ordering::Relaxed);
                    c.total_ms.fetch_add(ms, Ordering::Relaxed);
                }
            }
        }
    }
}

impl std::io::Write for LogSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        for line in text.lines() {
            self.scan(line);
        }
        std::io::stderr().write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogSink {
    type Writer = LogSink;

    fn make_writer(&'a self) -> LogSink {
        self.clone()
    }
}

/// Threads and CPU seconds of this process (Linux `/proc`).
fn process_usage() -> (u64, f64) {
    let threads = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("Threads:").and_then(|v| v.trim().parse::<u64>().ok())))
        .unwrap_or(0);
    let cpu = std::fs::read_to_string("/proc/self/stat")
        .ok()
        .map(|s| {
            // Fields after the closing parenthesis of the command name: state is field 3, utime 14, stime 15 (1-based).
            let rest = s.rsplit_once(')').map_or("", |(_, r)| r);
            let f: Vec<&str> = rest.split_whitespace().collect();
            let tick = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            (tick(11) + tick(12)) / 100.0
        })
        .unwrap_or(0.0);
    (threads, cpu)
}

#[tokio::main]
async fn run_node(
    data_dir: PathBuf,
    grpc: SocketAddr,
    rpc: SocketAddr,
    run_for: u64,
    block_every: u64,
    replay_micros: u64,
    tips_file: Option<PathBuf>,
) -> anyhow::Result<()> {
    let sink = LogSink::default();
    tracing_subscriber::fmt()
        .with_writer(sink.clone())
        .with_ansi(false)
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let keys = Arc::new(DevnetKeys::derive()?);
    let genesis = genesis::build(&keys.launch_genesis_config()?)?;
    std::fs::create_dir_all(&data_dir)?;
    let node = Node::open(&data_dir, Some(&genesis))?;
    let shared = Shared::new(node, None).with_devnet(Arc::clone(&keys));
    shared.use_replay(Arc::new(MemoReplay::new(StandIn { spin: Duration::from_micros(replay_micros) })));

    let backend: Arc<dyn Backend> = Arc::new(shared.clone());
    let b = Arc::clone(&backend);
    tokio::spawn(async move {
        if let Err(e) = swanomaly_rpc::grpc::serve(b, grpc, None).await {
            eprintln!("gRPC server stopped: {e}");
        }
    });
    let b = Arc::clone(&backend);
    tokio::spawn(async move {
        if let Err(e) = swanomaly_rpc::serve(b, RpcConfig::new(rpc)).await {
            eprintln!("JSON-RPC server stopped: {e}");
        }
    });

    let stop = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    let (cpu_at_start_threads, cpu_at_start) = process_usage();

    // Lock probe: how long a trivial call that takes the node lock waits.
    let probe: Arc<Mutex<Vec<u64>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let (shared, probe, stop) = (shared.clone(), Arc::clone(&probe), Arc::clone(&stop));
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let t = Instant::now();
                let _ = shared.header(BlockId::Tip);
                let us = u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX);
                if let Ok(mut p) = probe.lock() {
                    p.push(us);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        });
    }

    // Thread and CPU sampler.
    let max_threads = Arc::new(AtomicU64::new(cpu_at_start_threads));
    {
        let (max_threads, stop) = (Arc::clone(&max_threads), Arc::clone(&stop));
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                max_threads.fetch_max(process_usage().0, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(250));
            }
        });
    }

    // Block producer: a block every `block_every` seconds, through the devnet's own code path.
    let produced = Arc::new(AtomicU64::new(0));
    let producer_times: Arc<Mutex<Vec<u64>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let (shared, keys, produced, times) =
            (shared.clone(), Arc::clone(&keys), Arc::clone(&produced), Arc::clone(&producer_times));
        let tips = tips_file.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(block_every.max(1)));
            tick.tick().await;
            loop {
                tick.tick().await;
                let (s, k) = (shared.clone(), Arc::clone(&keys));
                let t = Instant::now();
                let out = tokio::task::spawn_blocking(move || {
                    let mut rng = StdRng::seed_from_u64(7);
                    produce_block_unless(&s, &k, &mut rng, &[])
                })
                .await;
                let us = u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX);
                if let Ok(mut v) = times.lock() {
                    v.push(us);
                }
                match out {
                    Ok(Ok(Some(swanomaly_node::chain::Accepted::Extended { height, .. }))) => {
                        produced.fetch_add(1, Ordering::Relaxed);
                        if let Some(path) = &tips {
                            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                                let _ = writeln!(f, "{height} {}", unix_ms());
                            }
                        }
                    }
                    other => eprintln!("producer: {other:?}"),
                }
            }
        });
    }

    tokio::time::sleep(Duration::from_millis(500)).await;
    println!("READY");
    let _ = std::io::stdout().flush();
    tokio::time::sleep(Duration::from_secs(run_for)).await;
    stop.store(true, Ordering::Relaxed);

    let wall = started.elapsed().as_secs_f64();
    let (threads_now, cpu_now) = process_usage();
    let probe_samples = probe.lock().map(|p| p.clone()).unwrap_or_default();
    let producer_samples = producer_times.lock().map(|p| p.clone()).unwrap_or_default();
    let c = &sink.0;
    let height = shared.header(BlockId::Tip).ok().flatten().map_or(0, |(_, h)| h.height);
    let out = json!({
        "node": {
            "wall_seconds": wall,
            "final_height": height,
            "blocks_produced": produced.load(Ordering::Relaxed),
            "threads_max": max_threads.load(Ordering::Relaxed).max(threads_now),
            "cpu_cores_used_avg": (cpu_now - cpu_at_start) / wall.max(0.001),
            "lock_probe_tip_header_every_25ms": summary(&probe_samples),
            "producer_block_total": summary(&producer_samples),
            "log_slow_operations_over_300ms": {
                "lock_waits_of_template_or_block_calls": c.block_lock_wait.load(Ordering::Relaxed),
                "share_lock_waits": c.share_lock_wait.load(Ordering::Relaxed),
                "slow_template_builds": c.slow_template.load(Ordering::Relaxed),
                "slow_block_acceptances": c.slow_block.load(Ordering::Relaxed),
                "slow_share_replays": c.slow_share_replay.load(Ordering::Relaxed),
                "slow_attempt_replays": c.slow_attempt_replay.load(Ordering::Relaxed),
                "other_warnings": c.other_warnings.load(Ordering::Relaxed),
                "longest_ms": c.longest_ms.load(Ordering::Relaxed),
                "sum_of_logged_ms": c.total_ms.load(Ordering::Relaxed),
            },
            "stand_in_replay_micros": replay_micros,
        }
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    std::process::exit(0);
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Client side
// ---------------------------------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Series {
    ok_us: Vec<u64>,
    refused: u64,
    errors: u64,
    detail: HashMap<String, u64>,
}

#[derive(Default)]
struct Stats {
    measuring: AtomicBool,
    kinds: Mutex<HashMap<&'static str, Series>>,
    first_seen: Mutex<Vec<(u32, u64, u64)>>,
}

impl Stats {
    fn record(&self, kind: &'static str, took: Duration, outcome: Outcome) {
        if !self.measuring.load(Ordering::Relaxed) {
            return;
        }
        let us = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
        let Ok(mut kinds) = self.kinds.lock() else { return };
        let s = kinds.entry(kind).or_default();
        match outcome {
            Outcome::Ok(detail) => {
                s.ok_us.push(us);
                if let Some(d) = detail {
                    *s.detail.entry(d).or_default() += 1;
                }
            }
            Outcome::Refused => s.refused += 1,
            Outcome::Error(e) => {
                s.errors += 1;
                *s.detail.entry(format!("error: {e}")).or_default() += 1;
            }
        }
    }
}

enum Outcome {
    Ok(Option<String>),
    Refused,
    Error(String),
}

fn from_status(r: Result<Option<String>, tonic::Status>) -> Outcome {
    match r {
        Ok(d) => Outcome::Ok(d),
        Err(s) if s.code() == tonic::Code::ResourceExhausted => Outcome::Refused,
        Err(s) => Outcome::Error(format!("{:?}", s.code())),
    }
}

fn client_ip(mode: &str, i: u32) -> IpAddr {
    if mode == "one" {
        return IpAddr::V4(Ipv4Addr::LOCALHOST);
    }
    // 127.1.x.y: one address per client, far from 127.0.0.1 where the node listens.
    let n = i + 1;
    IpAddr::V4(Ipv4Addr::new(127, 1, u8::try_from((n >> 8) & 0xff).unwrap_or(0), u8::try_from(n & 0xff).unwrap_or(1)))
}

fn miner_address(i: u32) -> anyhow::Result<String> {
    let secret = tagged_hash("swanomaly/loadtest/miner", &i.to_le_bytes());
    let address = Address::from_ed25519_public_key(&KeyPair::from_secret(&secret).public_key());
    Ok(address.encode(Network::Devnet)?)
}

/// A share the stand-in engine accepts: the nonce search only has to meet the public ticket condition.
fn find_share(template: &Template, template_hash: &Hash, salt: u64) -> Option<ShareLeaf> {
    for counter in 0..200_000u64 {
        let nonce = tagged_hash(
            "swanomaly/loadtest/nonce",
            &[&template_hash[..], &salt.to_le_bytes(), &counter.to_le_bytes()].concat(),
        );
        let seed = attempt_seed(template_hash, &nonce);
        let digest = trace_digest(&seed);
        let t = ticket(&digest, template_hash);
        if ticket_wins_share(&t, template.difficulty_bits, template.rarity_bits) {
            return Some(ShareLeaf { template: template.clone(), nonce, trace_digest: digest, ticket: t });
        }
    }
    None
}

async fn json_rpc(local: IpAddr, addr: SocketAddr, body: &str) -> Result<Value, String> {
    let socket = tokio::net::TcpSocket::new_v4().map_err(|e| e.to_string())?;
    socket.bind(SocketAddr::new(local, 0)).map_err(|e| e.to_string())?;
    let mut stream = socket.connect(addr).await.map_err(|e| e.to_string())?;
    let request = format!(
        "POST / HTTP/1.1\r\nHost: node\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.map_err(|e| e.to_string())?;
    let start = raw.iter().position(|b| *b == b'{').ok_or("no JSON in the answer")?;
    serde_json::Deserializer::from_slice(&raw[start..])
        .into_iter::<Value>()
        .next()
        .ok_or("empty answer")?
        .map_err(|e| e.to_string())
}

struct ClientEnv {
    stats: Arc<Stats>,
    stop: Arc<AtomicBool>,
    grpc_url: String,
    rpc: SocketAddr,
    share_ms: u64,
    read_ms: u64,
    poll_ms: u64,
}

async fn jitter_sleep(ms: u64, rng: &mut StdRng) {
    let f = rng.random_range(0.5..1.5);
    tokio::time::sleep(Duration::from_micros((ms as f64 * 1000.0 * f) as u64)).await;
}

fn decode_template(reply: &pb::TemplateReply) -> Option<(Template, Hash)> {
    let template: Template = borsh::from_slice(&reply.template).ok()?;
    let hash: Hash = reply.template_hash.as_slice().try_into().ok()?;
    Some((template, hash))
}

async fn one_client(i: u32, ip: IpAddr, env: Arc<ClientEnv>) -> anyhow::Result<()> {
    let miner = miner_address(i)?;
    let endpoint =
        tonic::transport::Endpoint::from_shared(env.grpc_url.clone())?.local_address(Some(ip)).tcp_nodelay(true);
    let channel = endpoint.connect_lazy();
    let current: Arc<Mutex<Option<(Template, Hash)>>> = Arc::new(Mutex::new(None));
    let mut seeds = StdRng::seed_from_u64(u64::from(i) + 1);

    // Work stream.
    {
        let (env, current, miner, channel) = (Arc::clone(&env), Arc::clone(&current), miner.clone(), channel.clone());
        tokio::spawn(async move {
            let mut client = NodeClient::new(channel);
            let mut last_height = 0u64;
            while !env.stop.load(Ordering::Relaxed) {
                let started = Instant::now();
                let opened =
                    client.subscribe_work(pb::TemplateRequest { miner: miner.clone(), ..Default::default() }).await;
                let mut stream = match opened {
                    Ok(r) => r.into_inner(),
                    Err(s) => {
                        env.stats.record("subscribe_work_open", started.elapsed(), from_status(Err(s)));
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        continue;
                    }
                };
                let mut first = true;
                loop {
                    match stream.message().await {
                        Ok(Some(reply)) => {
                            if first {
                                env.stats.record("subscribe_work_first_template", started.elapsed(), Outcome::Ok(None));
                                first = false;
                            }
                            if let Some((t, h)) = decode_template(&reply) {
                                if t.height != last_height {
                                    last_height = t.height;
                                    if let Ok(mut f) = env.stats.first_seen.lock() {
                                        f.push((i, t.height, unix_ms()));
                                    }
                                }
                                if let Ok(mut c) = current.lock() {
                                    *c = Some((t, h));
                                }
                            }
                        }
                        Ok(None) => break,
                        Err(s) => {
                            env.stats.record("subscribe_work_stream", started.elapsed(), from_status(Err(s)));
                            break;
                        }
                    }
                    if env.stop.load(Ordering::Relaxed) {
                        return;
                    }
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }

    // Shares.
    {
        let (env, current, channel) = (Arc::clone(&env), Arc::clone(&current), channel.clone());
        let mut rng = StdRng::seed_from_u64(seeds.random::<u64>());
        tokio::spawn(async move {
            let mut client = NodeClient::new(channel);
            let mut salt = u64::from(i) << 32;
            while !env.stop.load(Ordering::Relaxed) {
                jitter_sleep(env.share_ms, &mut rng).await;
                let work = current.lock().ok().and_then(|c| c.clone());
                let Some((template, hash)) = work else { continue };
                salt += 1;
                let Some(share) = find_share(&template, &hash, salt) else { continue };
                let Ok(raw) = encode(&share) else { continue };
                let t = Instant::now();
                let r = client.submit_share(pb::RawRequest { raw }).await.map(|r| Some(r.into_inner().status));
                env.stats.record("submit_share", t.elapsed(), from_status(r));
            }
        });
    }

    // Unary template polls.
    {
        let (env, channel) = (Arc::clone(&env), channel.clone());
        let mut rng = StdRng::seed_from_u64(seeds.random::<u64>());
        let miner = miner.clone();
        tokio::spawn(async move {
            let mut client = NodeClient::new(channel);
            while !env.stop.load(Ordering::Relaxed) {
                jitter_sleep(env.poll_ms, &mut rng).await;
                let t = Instant::now();
                let r = client
                    .get_template(pb::TemplateRequest { miner: miner.clone(), ..Default::default() })
                    .await
                    .map(|_| None);
                env.stats.record("get_template", t.elapsed(), from_status(r));
            }
        });
    }

    // JSON-RPC reads.
    {
        let env = Arc::clone(&env);
        let mut rng = StdRng::seed_from_u64(seeds.random::<u64>());
        tokio::spawn(async move {
            let methods: [(&'static str, Value); 5] = [
                ("rpc_get_network_info", json!({})),
                ("rpc_get_header", json!({"height": 1})),
                ("rpc_get_table_registry", json!({})),
                ("rpc_get_difficulty", json!({})),
                ("rpc_get_draw", json!({})),
            ];
            let mut k = usize::try_from(i).unwrap_or(0);
            while !env.stop.load(Ordering::Relaxed) {
                jitter_sleep(env.read_ms, &mut rng).await;
                k += 1;
                let (label, params) = &methods[k % methods.len()];
                let method = label.trim_start_matches("rpc_");
                let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
                let t = Instant::now();
                let outcome = match json_rpc(ip, env.rpc, &body).await {
                    Ok(v) if v.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64) == Some(-32_005) => {
                        Outcome::Refused
                    }
                    Ok(v) if v.get("error").is_some() => Outcome::Error(v["error"]["message"].to_string()),
                    Ok(_) => Outcome::Ok(None),
                    Err(e) => Outcome::Error(e),
                };
                env.stats.record(label, t.elapsed(), outcome);
            }
        });
    }
    Ok(())
}

#[tokio::main]
async fn run_clients(
    grpc_url: String,
    rpc: SocketAddr,
    clients: u32,
    seconds: u64,
    ips: String,
    share_ms: u64,
    read_ms: u64,
    poll_ms: u64,
    tips_file: Option<PathBuf>,
) -> anyhow::Result<()> {
    anyhow::ensure!(ips == "one" || ips == "distinct", "--ips is `one` or `distinct`");
    let stats = Arc::new(Stats::default());
    let stop = Arc::new(AtomicBool::new(false));
    let env = Arc::new(ClientEnv {
        stats: Arc::clone(&stats),
        stop: Arc::clone(&stop),
        grpc_url,
        rpc,
        share_ms,
        read_ms,
        poll_ms,
    });

    // Ramp up over a few seconds (a restart of every miner at once is a different test).
    let ramp = Duration::from_millis((u64::from(clients) * 10).clamp(2_000, 20_000));
    let per_client = ramp / clients.max(1);
    for i in 0..clients {
        one_client(i, client_ip(&ips, i), Arc::clone(&env)).await?;
        tokio::time::sleep(per_client).await;
    }
    tokio::time::sleep(Duration::from_secs(5)).await; // settle: the first templates are built, caches warm
    stats.measuring.store(true, Ordering::Relaxed);
    let started = Instant::now();
    tokio::time::sleep(Duration::from_secs(seconds)).await;
    stats.measuring.store(false, Ordering::Relaxed);
    let wall = started.elapsed().as_secs_f64();
    stop.store(true, Ordering::Relaxed);

    let mut report = serde_json::Map::new();
    let mut total_slow = 0u64;
    {
        let kinds = stats.kinds.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
        let mut names: Vec<_> = kinds.keys().copied().collect();
        names.sort_unstable();
        for name in names {
            let s = &kinds[name];
            let mut entry = summary(&s.ok_us);
            let slow = entry["over_300ms"].as_u64().unwrap_or(0);
            // `subscribe_work_first_template` is an opening latency, and `subscribe_work_stream` a stream that ended: neither is a call time.
            if name != "subscribe_work_stream" {
                total_slow += slow;
            }
            if let Some(o) = entry.as_object_mut() {
                o.insert("refused_rate_limited".into(), json!(s.refused));
                o.insert("errors".into(), json!(s.errors));
                o.insert("detail".into(), json!(s.detail));
            }
            report.insert(name.to_string(), entry);
        }
    }

    // How late each client got the work of a new block (needs the node's tips file).
    if let Some(path) = &tips_file {
        let tips: HashMap<u64, u64> = std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut p = l.split_whitespace();
                Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?))
            })
            .collect();
        let mut delays: Vec<u64> = Vec::new();
        let mut never = 0u64;
        if let Ok(seen) = stats.first_seen.lock() {
            for (_, height, at) in seen.iter() {
                if let Some(found) = tips.get(&(height - 1)) {
                    delays.push(at.saturating_sub(*found) * 1000);
                }
            }
            let expected = tips.len() as u64 * u64::from(clients);
            never = expected.saturating_sub(delays.len() as u64);
        }
        let mut entry = summary(&delays);
        if let Some(o) = entry.as_object_mut() {
            o.insert("work_not_received_for_a_block".into(), json!(never));
            o.insert(
                "note".into(),
                json!("ms between the block being accepted and a client receiving the template that builds on it"),
            );
        }
        report.insert("work_delay_after_new_block".into(), entry);
    }

    let out = json!({
        "clients": {
            "count": clients,
            "ips": ips,
            "measured_seconds": wall,
            "share_interval_ms": share_ms,
            "read_interval_ms": read_ms,
            "poll_interval_ms": poll_ms,
            "calls_over_300ms_total": total_slow,
            "calls_over_300ms_per_hour_extrapolated": (total_slow as f64 / wall.max(0.001) * 3600.0).round(),
            "by_call": report,
        }
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    std::process::exit(0);
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Cmd::Node { data_dir, grpc, rpc, run_for, block_every, replay_micros, tips_file } => {
            run_node(data_dir, grpc, rpc, run_for, block_every, replay_micros, tips_file)
        }
        Cmd::Clients {
            grpc_url,
            rpc,
            clients,
            seconds,
            ips,
            share_interval_ms,
            read_interval_ms,
            poll_interval_ms,
            tips_file,
        } => run_clients(
            grpc_url,
            rpc,
            clients,
            seconds,
            ips,
            share_interval_ms,
            read_interval_ms,
            poll_interval_ms,
            tips_file,
        ),
    }
}
