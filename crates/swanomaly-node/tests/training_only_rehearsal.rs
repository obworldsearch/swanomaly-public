//! Rehearsal of a development genesis with the training-only table SPA-10 (draft of ADR 0172): the seven launch tables and SPA-10, several
//! independent node PROCESSES on loopback (each a copy of this test binary running the real node loop), a producer, restarts after a hard
//! kill, a sync from genesis, a fast sync, a missing and an altered dataset file, a full replay and a reorganisation.
//!
//! Needs the real files of the six other real-data models in `SWANOMALY_REAL_DATA_DIR` (`1003 1004 8006 9001 9004 15001 .rds`) and the file
//! of table 8010 (`8010.rds`, the pinned file of model version 2). PHY-12 keeps its simulator task.
//!
//! `SWANOMALY_REAL_DATA_DIR=<dir> cargo test --release -p swanomaly-node --features devnet --test training_only_rehearsal -- --ignored
//! --nocapture rehearsal`

#![cfg(feature = "devnet")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::panic,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "a rehearsal script"
)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rand::SeedableRng;
use rand::rngs::StdRng;
use serde_json::{Value, json};
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_mined_train::real::{Dataset, TESS_TABLE, install};
use swanomaly_node::devnet::{DEVNET_GENESIS_TIME, DevnetKeys};
use swanomaly_node::genesis_file::GenesisFile;
use swanomaly_node::service::{Node, NodeConfig, Shared, produce_block_at};
use swanomaly_node::train::{RealChoice, use_real_data_with};
use swanomaly_primitives::Network;
use swanomaly_primitives::block::Block;
use swanomaly_primitives::hash::{encode, tagged_hash};
use swanomaly_primitives::params::{BPS_DENOMINATOR, CYGNETS_PER_SWNM, FEE_BURN_BPS};
use swanomaly_primitives::transaction::{KeySignature, SignedTransaction, Transaction, TxKind};
use swanomaly_rpc::{Backend, BlockId, dispatch};
use swanomaly_state::genesis::{self, Genesis};

const SEVEN: [&str; 7] = ["ATM-03", "ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"];
const IDS: [u32; 8] = [1003, 1004, 9001, 9004, 8006, 15001, 23012, TESS_TABLE];
const REAL: [(u32, u16); 6] = [(1003, 8), (1004, 8), (8006, 0), (9001, 0), (9004, 8), (15001, 4)];
/// Past the close of the first held-out window that has scores (block 1,439).
const TOP: u64 = 1_500;
/// The heights at which the producer is killed (no shutdown) and restarted.
const RESTARTS: [u64; 4] = [500, 800, 1100, 1400];

/// Signed transfers from the devnet faucet, each for this amount.
const TRANSFER_AMOUNT: u64 = 1_000_000;
/// The faucet's genesis balance (ADR 0087).
const FAUCET: u64 = 2_000 * CYGNETS_PER_SWNM;

fn signed_transfer(from: &KeyPair, nonce: u64, to: &KeyPair) -> SignedTransaction {
    let build = |fee| {
        let kind = TxKind::Transfer { to: to.address(), amount: TRANSFER_AMOUNT, memo: vec![] };
        let tx = Transaction { chain_id: Network::Devnet.chain_id(), sender: from.address(), nonce, fee, kind };
        let id = tx.id().unwrap();
        let signatures = vec![KeySignature::ed25519(0, from.public_key(), from.sign(&id))];
        SignedTransaction { tx, signatures }
    };
    let size = encode(&build(0)).unwrap().len();
    build(swanomaly_consensus::rules::minimum_fee(size))
}

/// Sends transfers to the producer while it builds, so that the blocks of the rehearsal carry transactions. A producer that is down
/// or a pending nonce is simply tried again.
fn send_transfers(port: u16, stop: &AtomicBool) {
    let faucet = DevnetKeys::derive().unwrap().faucet;
    let sender = faucet.address().encode(Network::Devnet).unwrap();
    let mut sent = 0u64;
    while !stop.load(Ordering::Relaxed) {
        if let Ok(account) = call(port, "get_account", &json!({ "address": sender })) {
            let nonce = account["nonce"].as_u64().unwrap();
            for n in nonce..nonce + 4 {
                sent += 1;
                let to = KeyPair::from_secret(&tagged_hash("swanomaly/rehearsal/recipient", &sent.to_le_bytes()));
                let raw = hex::encode(encode(&signed_transfer(&faucet, n, &to)).unwrap());
                let _ = call(port, "send_transaction", &json!({ "raw": raw }));
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("SWANOMALY_REAL_DATA_DIR").expect("SWANOMALY_REAL_DATA_DIR"))
}

fn install_file(path: &Path) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let ds = Dataset::parse(&bytes).map_err(|e| format!("{}: {e:?}", path.display()))?;
    install(ds).map_err(|e| format!("{}: {e:?}", path.display()))
}

fn install_others() {
    for (id, _) in REAL {
        install_file(&data_dir().join(format!("{id}.rds"))).unwrap();
    }
}

/// The development genesis: the launch tables at equal weights, their models on real data where the file is held, and SPA-10 added by the
/// same code as `genesis add-tess-table`.
fn genesis_file(keys: &DevnetKeys, tess: &[u8]) -> GenesisFile {
    let mut config = keys.genesis_config().unwrap();
    config.tables.retain(|t| SEVEN.contains(&String::from_utf8_lossy(&t.code).as_ref()));
    for t in &mut config.tables {
        t.base_weight = genesis::LAUNCH_BASE_WEIGHT;
    }
    let present: Vec<u32> = config.tables.iter().map(|t| t.table_id).collect();
    config.training.models.retain(|m| present.contains(&m.table_id));
    config.training.start_height = 0;
    let choices: Vec<RealChoice> = REAL
        .iter()
        .map(|(table_id, hidden)| RealChoice { table_id: *table_id, hidden: *hidden, k: 32, lr_q16: 32_768 })
        .collect();
    use_real_data_with(&mut config.training, &choices).unwrap();
    let mut file = GenesisFile::from_config(&config);
    file.add_tess_table(tess, 0, 32, 32_768).unwrap();
    file
}

fn read_genesis(path: &Path) -> Genesis {
    let file: GenesisFile = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    genesis::build(&file.to_config().unwrap()).unwrap()
}

// ---- A node process ------------------------------------------------------------------------------------------------------------------

/// Not a test: the body of a node process. Does nothing unless the parent set `REHEARSAL_DIR`.
#[test]
#[ignore = "run by `rehearsal` as a child process"]
fn child_node() {
    let Ok(dir) = std::env::var("REHEARSAL_DIR") else { return };
    let dir = PathBuf::from(dir);
    let var = |k: &str| std::env::var(k).ok();
    let port = |k: &str| var(k).unwrap().parse::<u16>().unwrap();
    // The node's own messages, with their times, go to node.log: a failed run must be explainable afterwards.
    let _ = tracing_subscriber::fmt().with_env_filter("info,libp2p=warn").with_ansi(false).try_init();
    install_others();
    if let Some(tess) = var("REHEARSAL_TESS")
        && let Err(e) = install_file(Path::new(&tess))
    {
        eprintln!("REFUSED dataset file: {e}");
        std::process::exit(3);
    }
    let g = read_genesis(Path::new(&var("REHEARSAL_GENESIS").unwrap()));
    std::fs::create_dir_all(&dir).unwrap();
    let identity = dir.join("p2p-identity");
    if !identity.exists() {
        std::fs::write(&identity, swanomaly_p2p::Keypair::generate_ed25519().to_protobuf_encoding().unwrap()).unwrap();
    }
    let producer = var("REHEARSAL_PRODUCE").is_some().then(|| Arc::new(DevnetKeys::derive().unwrap()));
    let fast_sync = var("REHEARSAL_CHECKPOINT").map(|c| c.parse().unwrap());
    // Loopback, unless nodes outside this host are to reach this one (the Windows nodes of the outside comparison).
    let ip = var("REHEARSAL_LISTEN").unwrap_or_else(|| "127.0.0.1".into());
    let config = NodeConfig {
        data_dir: dir,
        genesis: Some(g),
        rpc: Some(format!("{ip}:{}", port("REHEARSAL_RPC")).parse().unwrap()),
        grpc: var("REHEARSAL_GRPC").map(|p| format!("127.0.0.1:{p}").parse().unwrap()),
        trusted_proxies: swanomaly_rpc::TrustedProxies::none(),
        metrics: None,
        p2p_listen: vec![format!("/ip4/{ip}/tcp/{}", port("REHEARSAL_P2P")).parse().unwrap()],
        max_inbound: None,
        single_link: false,
        mesh_publish: false,
        help: None,
        serve_limit_mb_per_hour: None,
        bootnodes: var("REHEARSAL_BOOT").into_iter().map(|b| b.parse().unwrap()).collect(),
        dns_seeds: Some(Vec::new()),
        asmap: None,
        fast_sync,
        snapshot_interval: 20,
        devnet: producer.clone(),
        produce_every: producer.map(|_| Duration::from_millis(5)),
        leave_to_miners: Vec::new(),
        schedule_time: true,
        reorg_guard: 720,
        prune: false,
        // The parent installs the data files in this process.
        real_data_dir: None,
        mine_while_behind: false,
    };
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    if let Err(e) = rt.block_on(swanomaly_node::service::run(config)) {
        eprintln!("REFUSED start: {e:#}");
        std::process::exit(4);
    }
}

struct Proc {
    child: Child,
    rpc: u16,
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Spawn<'a> {
    root: &'a Path,
    genesis: &'a Path,
    tess: Option<PathBuf>,
}

impl Spawn<'_> {
    fn node(&self, name: &str, ports: u16, extra: &[(&str, String)]) -> Proc {
        let dir = self.root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let log = std::fs::File::options().create(true).append(true).open(dir.join("node.log")).unwrap();
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["child_node", "--exact", "--ignored", "--nocapture"])
            .env("REHEARSAL_DIR", &dir)
            .env("REHEARSAL_GENESIS", self.genesis)
            .env("REHEARSAL_RPC", ports.to_string())
            .env("REHEARSAL_P2P", (ports + 1).to_string())
            .env_remove("REHEARSAL_TESS")
            .stdout(Stdio::from(log.try_clone().unwrap()))
            .stderr(Stdio::from(log));
        if let Some(t) = &self.tess {
            cmd.env("REHEARSAL_TESS", t);
        }
        for (k, v) in extra {
            cmd.env(k, v);
        }
        Proc { child: cmd.spawn().unwrap(), rpc: ports }
    }

    fn boot(&self, name: &str, ports: u16) -> String {
        let path = self.root.join(name).join("p2p-identity");
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(bytes) = std::fs::read(&path)
                && let Ok(key) = swanomaly_p2p::Keypair::from_protobuf_encoding(&bytes)
            {
                return format!("/ip4/127.0.0.1/tcp/{}/p2p/{}", ports + 1, key.public().to_peer_id());
            }
            assert!(Instant::now() < deadline, "no identity for {name}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn call(port: u16, method: &str, params: &Value) -> Result<Value, String> {
    for _ in 0..60 {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
        let mut socket = std::net::TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
        socket.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let request = format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(request.as_bytes()).map_err(|e| e.to_string())?;
        let mut reply = Vec::new();
        socket.read_to_end(&mut reply).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&reply).into_owned();
        let payload = text.split("\r\n\r\n").nth(1).ok_or("no body")?;
        let value: Value = serde_json::from_str(payload).map_err(|e| format!("{e}: {payload}"))?;
        if let Some(error) = value.get("error") {
            if error.to_string().contains("rate") {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            return Err(error.to_string());
        }
        return Ok(value["result"].clone());
    }
    Err("rate limited".into())
}

fn height(port: u16) -> Option<u64> {
    call(port, "get_network_info", &json!({})).ok()?["height"].as_u64()
}

fn wait_height(port: u16, target: u64, seconds: u64) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(h) = height(port)
            && h >= target
        {
            return h;
        }
        assert!(Instant::now() < deadline, "node on port {port} did not reach height {target} in {seconds} s");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn header(port: u16, h: u64) -> (Value, Value) {
    let v = call(port, "get_header", &json!({ "height": h })).unwrap()["header"].clone();
    (v["hash"].clone(), v["state_root"].clone())
}

fn models(port: u16, at: Option<u64>) -> Vec<Value> {
    IDS.iter().map(|id| call(port, "get_model", &json!({ "table_id": id, "height": at })).unwrap()).collect()
}

fn same_view(label: &str, a: u16, b: u16, h: u64) {
    assert_eq!(header(a, h), header(b, h), "{label}: header and state root at {h}");
    assert_eq!(models(a, None), models(b, None), "{label}: the eight models");
    eprintln!("  {label}: same hash, state root {} and 8 models at height {h}", header(a, h).1.as_str().unwrap_or("?"));
}

fn refused(mut p: Proc, expected_code: i32) -> String {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if let Some(status) = p.child.try_wait().unwrap() {
            assert_eq!(status.code(), Some(expected_code));
            break;
        }
        assert!(Instant::now() < deadline, "the node did not stop");
        std::thread::sleep(Duration::from_millis(100));
    }
    String::new()
}

fn refusal(root: &Path, name: &str) -> String {
    let log = std::fs::read_to_string(root.join(name).join("node.log")).unwrap();
    log.lines().find(|l| l.contains("REFUSED")).unwrap_or("").to_string()
}

#[test]
#[ignore = "rehearsal: needs SWANOMALY_REAL_DATA_DIR and several minutes"]
fn rehearsal() {
    let started = Instant::now();
    // Never deleted, passing or failing: the node logs and databases are the evidence of the run.
    let root = tempfile::Builder::new().prefix("rehearsal-").tempdir().unwrap().keep();
    eprintln!("node folders and logs kept in {}", root.display());
    let keys = DevnetKeys::derive().unwrap();
    install_others();
    let tess_path = data_dir().join("8010.rds");
    let tess = std::fs::read(&tess_path).unwrap();
    let file = genesis_file(&keys, &tess);
    let genesis_path = root.join("genesis.json");
    std::fs::write(&genesis_path, serde_json::to_vec_pretty(&file).unwrap()).unwrap();
    let g = read_genesis(&genesis_path);
    eprintln!(
        "genesis {} with tables {:?}",
        hex::encode(g.hash),
        file.tables.iter().map(|t| (&t.code, t.base_weight)).collect::<Vec<_>>()
    );

    // 1. Missing and altered dataset files: the node refuses to start.
    let missing = Spawn { root: &root, genesis: &genesis_path, tess: None };
    refused(missing.node("missing", 39_100, &[]), 4);
    eprintln!("1. missing 8010 file -> {}", refusal(&root, "missing"));
    let mut bytes = tess.clone();
    *bytes.last_mut().unwrap() ^= 1;
    let altered_path = root.join("altered.rds");
    std::fs::write(&altered_path, &bytes).unwrap();
    let altered = Spawn { root: &root, genesis: &genesis_path, tess: Some(altered_path) };
    refused(altered.node("altered", 39_102, &[]), 3);
    eprintln!("1. altered 8010 file -> {}", refusal(&root, "altered"));

    // 2. A producer and a follower from genesis; the follower is killed (no shutdown) and restarted.
    let spawn = Spawn { root: &root, genesis: &genesis_path, tess: Some(tess_path.clone()) };
    let producer = spawn.node("producer", 39_110, &[("REHEARSAL_PRODUCE", "1".into())]);
    let boot = spawn.boot("producer", 39_110);
    // With `REHEARSAL_SHARE` set, nodes outside this process tree follow the producer: they need the genesis file and its address.
    let share = std::env::var("REHEARSAL_SHARE").ok().map(PathBuf::from);
    if let Some(share) = &share {
        std::fs::copy(&genesis_path, share.join("genesis.json")).unwrap();
        std::fs::write(share.join("boot.txt"), &boot).unwrap();
    }
    let follower = spawn.node("follower", 39_120, &[("REHEARSAL_BOOT", boot.clone())]);
    wait_height(follower.rpc, 300, 14_400);
    let at = height(follower.rpc).unwrap();
    drop(follower);
    std::thread::sleep(Duration::from_secs(3));
    let restart = Instant::now();
    let follower = spawn.node("follower", 39_120, &[("REHEARSAL_BOOT", boot.clone())]);
    let back = wait_height(follower.rpc, at, 600);
    eprintln!(
        "2. follower killed at height {at}, at height {back} again {:.1} s after its restart",
        restart.elapsed().as_secs_f64()
    );

    // 2b. The producer is killed at several heights and restarted as the producer: it holds the same blocks and models and goes on
    // producing. The time each restart takes to answer is printed.
    let stop = Arc::new(AtomicBool::new(false));
    let traffic = {
        let stop = stop.clone();
        std::thread::spawn(move || send_transfers(39_110, &stop))
    };
    let mut producer = producer;
    for target in RESTARTS {
        wait_height(producer.rpc, target, 28_800);
        let at = height(producer.rpc).unwrap();
        let before = (header(producer.rpc, at), models(producer.rpc, Some(at)));
        drop(producer);
        std::thread::sleep(Duration::from_secs(3));
        let restart = Instant::now();
        eprintln!("2b. producer killed at height {at}, restarting");
        producer = spawn.node("producer", 39_110, &[("REHEARSAL_PRODUCE", "1".into())]);
        wait_height(producer.rpc, at, 600);
        let answered = restart.elapsed().as_secs_f64();
        assert_eq!(before, (header(producer.rpc, at), models(producer.rpc, Some(at))), "producer restart at {at}");
        wait_height(producer.rpc, at + 20, 3_600);
        eprintln!(
            "2b. producer killed at height {at} answered {answered:.1} s after its restart: same hash, state root and 8 models, and it produces again"
        );
    }

    // 3. Across the windows; then the producer itself is killed and restarted as a plain node.
    wait_height(producer.rpc, TOP, 43_200);
    eprintln!("3. producer at {TOP} after {} s", started.elapsed().as_secs());
    stop.store(true, Ordering::Relaxed);
    traffic.join().unwrap();
    drop(producer);
    let restart = Instant::now();
    let producer = spawn.node("producer", 39_110, &[]);
    let top = wait_height(producer.rpc, TOP, 120);
    eprintln!("3. producer restarted as a plain node answered after {:.1} s", restart.elapsed().as_secs_f64());
    let follower_boot = [("REHEARSAL_BOOT", boot.clone())];
    drop(follower);
    let follower = spawn.node("follower", 39_120, &follower_boot);
    wait_height(follower.rpc, top, 7_200);
    same_view("follower (killed twice) vs producer", producer.rpc, follower.rpc, top);

    // 4. A new node syncing from genesis, and one fast-syncing from a snapshot before the window close.
    let t = Instant::now();
    let fresh = spawn.node("fresh", 39_130, &follower_boot);
    wait_height(fresh.rpc, top, 7_200);
    eprintln!("4. a new node synced {top} blocks from genesis in {} s", t.elapsed().as_secs());
    same_view("sync from genesis", producer.rpc, fresh.rpc, top);
    drop(fresh);
    let checkpoint = 1_420;
    let hash = header(producer.rpc, checkpoint).0.as_str().unwrap().to_string();
    let fast = spawn.node(
        "fast",
        39_140,
        &[("REHEARSAL_BOOT", boot.clone()), ("REHEARSAL_CHECKPOINT", format!("{checkpoint}:{hash}"))],
    );
    wait_height(fast.rpc, top, 7_200);
    same_view("fast sync at 1420", producer.rpc, fast.rpc, top);
    drop(fast);

    // 5. Weights at past heights, the same on two nodes; the training-only model advances by one step a block.
    for h in [top - 1_000, top - 100, top - 1] {
        let (a, b) = (models(producer.rpc, Some(h)), models(follower.rpc, Some(h)));
        assert_eq!(a, b, "models at {h}");
        assert_eq!(a[7]["version"], h);
        assert_eq!(a[7]["training_only"], true);
    }
    assert_eq!(models(producer.rpc, Some(top))[7], models(producer.rpc, None)[7]);
    let now = models(producer.rpc, None);
    for (i, id) in IDS.iter().enumerate() {
        let m = &now[i];
        let f = &m["last_frozen_window"];
        let brier =
            |k: &str| f[k].as_str().unwrap().parse::<f64>().unwrap() / f["n"].as_f64().unwrap() / 4_294_967_296.0;
        eprintln!(
            "5. table {id}: steps {}, hidden {}, window {} scored {} runs, Brier {:.4} vs constant {:.4}",
            m["version"],
            m["hidden"],
            f["window"],
            f["n"],
            brier("score_num"),
            brier("baseline_num")
        );
    }

    // 6. Full replay of the producer's blocks by a fresh chain in this process.
    let blocks: Vec<Block> = (1..=top)
        .map(|h| {
            let raw = call(producer.rpc, "get_block", &json!({ "height": h, "raw": true })).unwrap();
            borsh::from_slice(&hex::decode(raw["raw"].as_str().unwrap()).unwrap()).unwrap()
        })
        .collect();
    install_file(&tess_path).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let shared = Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None);
    let t = Instant::now();
    for b in &blocks {
        shared.accept(b.clone(), false).unwrap();
    }
    let replay_s = t.elapsed().as_secs_f64();
    let backend: &dyn Backend = &shared;
    for (i, id) in IDS.iter().enumerate() {
        let m = dispatch(backend, "get_model", &json!({ "table_id": id }), false).unwrap();
        assert_eq!(m, now[i], "replay: model {id}");
    }
    let tip = backend.block(BlockId::Tip).unwrap().unwrap();
    assert_eq!(tip.1.header.state_root, blocks.last().unwrap().header.state_root);
    eprintln!("6. full replay of {top} blocks: same state root and models, {replay_s:.1} s");
    // The transfers: what left the faucet and what the producer's payout account received are exactly what the blocks say.
    let (mut count, mut spent, mut to_miner, mut carrying) = (0u64, 0u64, 0u64, 0u64);
    for b in &blocks {
        let fees: u64 = b.body.transactions.iter().map(|t| t.tx.fee).sum();
        count += b.body.transactions.len() as u64;
        carrying += u64::from(!b.body.transactions.is_empty());
        spent += fees + TRANSFER_AMOUNT * b.body.transactions.len() as u64;
        let kept = u128::from(fees) * u128::from(BPS_DENOMINATOR - FEE_BURN_BPS) / u128::from(BPS_DENOMINATOR);
        to_miner += u64::try_from(kept).unwrap();
    }
    assert!(count > 1_000, "only {count} transfers in the chain");
    let balance = |k: &KeyPair| {
        let address = k.address().encode(Network::Devnet).unwrap();
        dispatch(backend, "get_account", &json!({ "address": address }), false).unwrap()["balance"].as_u64().unwrap()
    };
    assert_eq!(balance(&keys.faucet), FAUCET - spent, "faucet balance");
    assert_eq!(balance(&keys.miner), top * 270_000_000 + to_miner, "producer's payout balance");
    eprintln!("6b. {count} signed transfers in {carrying} of {top} blocks; faucet and payout balances exact");
    // The producer and the follower stay up until the outside nodes have been compared with them (file `release` in the share).
    if let Some(share) = &share {
        eprintln!("holding at height {top} for the outside comparison");
        let deadline = Instant::now() + Duration::from_secs(21_600);
        while !share.join("release").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    drop((producer, follower));

    // 7. Reorganisation: two branches from a common block; the node that switches ends with the weights of the winning branch.
    let open = || {
        let dir = tempfile::tempdir().unwrap();
        (Shared::new(Node::open(dir.path(), Some(&g)).unwrap(), None), dir)
    };
    let ((x, _dx), (y, _dy)) = (open(), open());
    let mut rng = StdRng::seed_from_u64(5);
    let model = |s: &Shared, at: Option<u64>| {
        let b: &dyn Backend = s;
        dispatch(b, "get_model", &json!({ "table_id": TESS_TABLE, "height": at }), false).unwrap()
    };
    let block = |s: &Shared, h: u64| -> Block {
        let b: &dyn Backend = s;
        b.block(BlockId::Height(h)).unwrap().unwrap().1
    };
    let common = 30;
    for h in 1..=common {
        produce_block_at(&x, &keys, &mut rng, DEVNET_GENESIS_TIME + 120 * h).unwrap();
        y.accept(block(&x, h), false).unwrap();
    }
    let fork = model(&x, None);
    for h in common + 1..=common + 6 {
        produce_block_at(&x, &keys, &mut rng, DEVNET_GENESIS_TIME + 120 * h).unwrap();
    }
    for h in common + 1..=common + 12 {
        produce_block_at(&y, &keys, &mut rng, DEVNET_GENESIS_TIME + 120 * h + 7).unwrap();
    }
    let lost = model(&x, None);
    for h in common + 1..=common + 12 {
        x.accept(block(&y, h), false).unwrap();
    }
    assert_eq!(model(&x, None), model(&y, None), "after the reorganisation");
    let root_of = |s: &Shared| {
        let b: &dyn Backend = s;
        b.block(BlockId::Tip).unwrap().unwrap().1.header.state_root
    };
    assert_eq!(root_of(&x), root_of(&y), "state roots after the reorganisation");
    assert_eq!(model(&x, Some(common)), fork, "the weights at the fork point are those before the branches");
    assert_ne!(model(&x, None)["weights"], lost["weights"]);
    assert_eq!(model(&x, None)["version"], common + 12);
    eprintln!(
        "7. reorganisation of 6 blocks: the switched node has the winning branch's weights, step {}",
        common + 12
    );
    eprintln!("rehearsal passed in {} s", started.elapsed().as_secs());
}

// Nothing in this file is run by `cargo test`: the three tests are `ignored` and need the dataset files.

/// Criterion "CPU cost": the wall time of one training step (with its held-out scoring) of each model of the rehearsal genesis, as a node
/// runs it. Run it under the CPU limit the measurement is meant for (`docker run --cpus 2`).
#[test]
#[ignore = "measurement: needs SWANOMALY_REAL_DATA_DIR"]
fn step_cost() {
    use swanomaly_primitives::hash::tagged_hash;
    use swanomaly_state::train::{ModelTrainer, TrainRequest};
    let keys = DevnetKeys::derive().unwrap();
    install_others();
    let file = genesis_file(&keys, &std::fs::read(data_dir().join("8010.rds")).unwrap());
    let config = file.to_config().unwrap();
    let trainer = swanomaly_node::train::ReferenceTrainer;
    eprintln!("| table | task | features | hidden | us per step (median of 200) |");
    for m in &config.training.models {
        let seeds = |tag: &str, n: u16, i: u32| -> Vec<_> {
            (0..u32::from(n)).map(|j| tagged_hash(tag, &[i.to_le_bytes(), j.to_le_bytes()].concat())).collect()
        };
        let mut times = Vec::new();
        for i in 0..200u32 {
            let (train, held) = (seeds("cost/train", m.params.k, i), seeds("cost/held", m.params.h, i));
            let request = TrainRequest {
                table_id: m.table_id,
                task_version: m.task_version,
                dim: m.dim,
                hidden: m.hidden,
                weights: &m.weights,
                params: &m.params,
                train_seeds: &train,
                heldout_seeds: &held,
                data_hash: m.data_hash,
            };
            let t = Instant::now();
            trainer.train(&request).unwrap();
            times.push(t.elapsed().as_secs_f64() * 1e6);
        }
        times.sort_by(f64::total_cmp);
        eprintln!("| {} | {} | {} | {} | {:.1} |", m.table_id, m.task_version, m.dim, m.hidden, times[100]);
    }
}
