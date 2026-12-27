//! `swanomaly-node`: the Swanomaly full node.

use std::io::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
#[cfg(feature = "devnet")]
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, Subcommand};

#[cfg(feature = "devnet")]
use swanomaly_node::devnet::DevnetKeys;
use swanomaly_node::genesis_file::GenesisFile;
use swanomaly_node::service::{self, HelpNetwork, NodeConfig, SyncState, SyncStatus};
use swanomaly_p2p::{Multiaddr, Reach};
use swanomaly_state::genesis::{self, family_band_violations, family_shares};
use tokio::sync::watch;

#[derive(Parser)]
#[command(name = "swanomaly-node", version, about = "Swanomaly full node")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(clap::Args)]
#[allow(clippy::struct_excessive_bools, reason = "independent command line switches")]
struct NetArgs {
    /// Data directory.
    #[arg(long)]
    data_dir: PathBuf,
    /// Directory with the real-data files (`<table id>.rds`, ADR 0146). Required when the genesis has a model on the real-data task:
    /// the file of each such model is read and must carry its pinned hash, or the node stops. Other files are not read.
    #[arg(long)]
    real_data_dir: Option<PathBuf>,
    /// JSON-RPC listen address.
    #[arg(long)]
    rpc: Option<SocketAddr>,
    /// gRPC listen address.
    #[arg(long)]
    grpc: Option<SocketAddr>,
    /// Reverse proxies (address or network, repeatable or comma-separated) whose `x-forwarded-for` the gRPC rate limit believes, so the
    /// limit counts the client of the proxy and not the proxy. Empty (the default): the socket peer is the client and the header is ignored.
    #[arg(long = "trusted-proxy", value_delimiter = ',')]
    trusted_proxies: Vec<String>,
    /// Prometheus metrics listen address (keep it on loopback or `WireGuard`).
    #[arg(long)]
    metrics: Option<SocketAddr>,
    /// P2P listen address (repeatable), e.g. /ip4/0.0.0.0/tcp/28600.
    #[arg(long = "p2p")]
    p2p: Vec<Multiaddr>,
    /// Inbound p2p connections accepted (default 125). A public entry node raises it: a node behind NAT takes two of them on each
    /// entry node it reaches, one by TCP and one by QUIC.
    #[arg(long)]
    max_inbound: Option<u32>,
    /// Send what this node publishes to its mesh peers only instead of to every peer: less upload on an entry node with many peers,
    /// slower and less certain delivery to the peers outside the mesh.
    #[arg(long)]
    mesh_publish: bool,
    /// Ask the home router to forward the --p2p ports to this node, so that others can connect to it. Off by default; only
    /// the peer-to-peer ports are asked for. The forwarding is removed when the node stops, and lapses within an hour if it is killed.
    #[arg(long)]
    upnp: bool,
    /// The port is forwarded on the router by hand: announce the public address the peers see, with this port.
    #[arg(long)]
    announce_port: Option<u16>,
    /// Ceiling on the sync answers given to peers, MB per hour (gossip is bounded by the number of connections).
    #[arg(long)]
    serve_limit_mb_per_hour: Option<u32>,
    /// Bootnode (repeatable), with its /p2p/<peer id> suffix.
    #[arg(long = "bootnode")]
    bootnodes: Vec<Multiaddr>,
    /// Signed list of entry points, with its minisign signature at `<file>.minisig`: its addresses are added to the boot nodes.
    /// A list that the mainnet release key did not sign is left aside, with an error in the log.
    #[arg(long)]
    entry_list: Option<PathBuf>,
    /// Deepest reorganisation accepted without operator confirmation (policy, A.3).
    #[arg(long, default_value_t = 720)]
    reorg_guard: u64,
    /// Pruned mode: keep only the last 10,000 block bodies (§6.18).
    #[arg(long)]
    prune: bool,
    /// DNS seed domain (repeatable); replaces the network's seed list.
    #[arg(long = "dns-seed")]
    dns_seeds: Vec<String>,
    /// IP-to-AS map (`<prefix>/<length> <ASN>` per line) to spread outbound peers across
    /// autonomous systems (§6.17).
    #[arg(long)]
    asmap: Option<PathBuf>,
    /// Fast sync from a peer's state snapshot at this trusted block, `<height>:<hash>` (§6.18).
    #[arg(long)]
    fast_sync: Option<swanomaly_node::fast_sync::Checkpoint>,
    /// Blocks between state snapshots (policy, A.8).
    #[arg(long, default_value_t = swanomaly_primitives::params::SNAPSHOT_INTERVAL)]
    snapshot_interval: u64,
    /// Hand out mining work even while the peers show that this node is catching up. By default it refuses until it is in step.
    /// This also lifts the mainnet rule that a node with peers to reach serves no work while it has none.
    #[arg(long)]
    mine_while_behind: bool,
}

#[derive(Subcommand)]
#[allow(
    clippy::large_enum_variant,
    reason = "parsed once at start-up; boxing the arguments would only complicate clap"
)]
enum Cmd {
    /// Local devnet node with a producer that mines with the reference simulators (§19.1).
    #[cfg(feature = "devnet")]
    Devnet {
        #[command(flatten)]
        net: NetArgs,
        /// Seconds between produced blocks.
        #[arg(long, default_value_t = 10)]
        block_time: u64,
        /// Milliseconds between produced blocks (overrides --block-time).
        #[arg(long)]
        block_time_ms: Option<u64>,
        /// Follow other devnet nodes without producing blocks.
        #[arg(long)]
        no_produce: bool,
        /// Table the simulated miner leaves to real miners (repeatable), e.g. 1011 for ATM-11.
        #[arg(long = "leave-to-miners")]
        leave_to_miners: Vec<u32>,
        /// Block timestamps follow the 120 s schedule (parent + 120) instead of the wall clock, so a devnet that produces blocks much
        /// faster than 120 s does not see its difficulty climb. Devnet testing only.
        #[arg(long)]
        schedule_time: bool,
        /// A genesis file built on the devnet keys (for example the exported devnet genesis
        /// with package hashes recorded by `genesis set-packages`).
        #[arg(long)]
        genesis: Option<PathBuf>,
    },
    /// Initialise a data directory from a genesis file (testnet, mainnet).
    Init {
        /// Data directory.
        #[arg(long)]
        data_dir: PathBuf,
        /// Genesis JSON file.
        #[arg(long)]
        genesis: PathBuf,
    },
    /// Run an initialised node.
    Run {
        #[command(flatten)]
        net: NetArgs,
        /// For a program that runs the node as its child (the miner): stop cleanly when the standard input is closed, write one
        /// `sync …` line to the standard output when the sync figures change (and every 5 s), and log to the standard error.
        #[arg(long)]
        supervised: bool,
    },
    /// Genesis tooling.
    Genesis {
        #[command(subcommand)]
        command: GenesisCmd,
    },
    /// Check a state snapshot against its recorded state root (§6.18).
    SnapshotVerify {
        /// Snapshot file (`<data-dir>/snapshots/<height>.snap`).
        file: PathBuf,
    },
}

#[derive(Subcommand)]
enum GenesisCmd {
    /// Write the devnet genesis as a JSON example.
    #[cfg(feature = "devnet")]
    ExportDevnet {
        /// Output file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write a genesis TEMPLATE of the seven launch tables (ADR 0135, ADR 0157, ADR 0166): equal weights, the founder's two 2-of-3
    /// policies, the tokenomics defaults. What only a ceremony, a signed package or a calibration can give is left at
    /// zero, so `genesis check` refuses the file until it is filled in. Prints what is still missing.
    ExportLaunch {
        /// `testnet` or `mainnet`.
        #[arg(long)]
        network: String,
        /// JSON file with the public keys of the two policies (`dev_fund`, `table_council`), three per policy. ADR 0144 (D1): each key is a hybrid
        /// key, one line `hybrid:` + the hex of the Ed25519 key and of the ML-DSA-65 key (about 3,970 characters). `swanomaly-founder founder-keys`
        /// writes this file from the six public key files of `swanomaly-founder keygen`.
        #[arg(long)]
        founder_keys: PathBuf,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Set the genesis time and the anchoring Bitcoin block hash (do it last: the block must be recent).
    SetLaunch {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// Genesis time, Unix seconds (the moment the chain is meant to start).
        #[arg(long)]
        timestamp: u64,
        /// Hash of a recent Bitcoin block (32 bytes, hex), read from two independent sources.
        #[arg(long)]
        bitcoin_block_hash: String,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Set the difficulty the chain starts at, in whole bits (12 to 160). Read an internal working paper first.
    SetDifficulty {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// Starting difficulty, whole bits.
        #[arg(long)]
        bits: u32,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// ADR 0172 (PROPOSED): add the training-only TESS light-curve table SPA-10 (base weight 0, trained on every block) on its dataset file.
    AddTessTable {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// The dataset file of table 8010 (RDS1, the pinned one of this build).
        #[arg(long)]
        real_data_file: PathBuf,
        /// Hidden units of the model (0: logistic, the default: a hidden layer overfits the small frozen set, ADR 0172).
        #[arg(long, default_value_t = 0)]
        hidden: u16,
        /// Training records per block.
        #[arg(long, default_value_t = 32)]
        k: u16,
        /// Learning rate, Q16.
        #[arg(long, default_value_t = 32_768)]
        lr_q16: i64,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Move the models of the tables that have a real-data file onto the real-data task (ADR 0146), with the file's training base rate as the
    /// held-out baseline. Checks the pinned hash of every file in `--real-data-dir` first.
    SetRealData {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// Directory with the real-data files (`<table id>.rds`).
        #[arg(long)]
        real_data_dir: PathBuf,
        /// JSON file `{"tables": [{"table_id", "hidden", "k", "lr_q16"}]}`: only the tables it names move onto their file, each with that layout,
        /// `K` and learning rate; the others keep their simulator task. Without it every table with a file moves, logistic, with the defaults.
        #[arg(long)]
        profile: Option<PathBuf>,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Put the testnet-program allocations (the `allocations.json` of `tools/testnet-ledger/allocate.py`, ADR 0147) into a genesis file.
    /// Run `genesis check` on the result: it enforces the pool and ceiling.
    SetAllocations {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// JSON array of `{ "address": "swnm1...", "amount": cygnets }`.
        #[arg(long)]
        allocations: PathBuf,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Set the founder's own wallet address: the Development Fund credits of every block go there instead of `DEV_FUND` (ADR 0164).
    /// It is fixed for the life of the chain. Run `genesis check` on the result.
    SetFounderPayout {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// The wallet address of the network (`swnm1...` on the mainnet). Public: no key is ever given to this tool.
        #[arg(long)]
        address: String,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Check a genesis file and print its hash and family weight report.
    Check {
        /// Genesis JSON file.
        file: PathBuf,
        /// Directory with the real-data files (`<table id>.rds`): when given, each file is also checked against the hash the genesis declares.
        #[arg(long)]
        real_data_dir: Option<PathBuf>,
    },
    /// Record the `calibration_commitment` of every table whose public calibration curve is compiled into this build (ADR 0019).
    /// The curves of this build are the devnet calibrations (see each table's README): a testnet or mainnet genesis needs the
    /// curves of its calibration campaign first, and this command says which tables it could not fill.
    SetCalibration {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
    /// Record the `package_hash` and `manifest_hash` of verified table packages in a genesis file
    /// (§9.12, B.8: every table is active from genesis with its package).
    SetPackages {
        /// Genesis JSON file to update.
        #[arg(long)]
        genesis: PathBuf,
        /// Package (`.aurpkg`), repeatable.
        #[arg(long = "package")]
        packages: Vec<PathBuf>,
        /// Release public key (hex), or `devnet`.
        #[arg(long)]
        release_key: String,
        /// Output genesis file.
        #[arg(long)]
        out: PathBuf,
    },
}

/// Records each package's hashes on the table entry its manifest names.
fn set_packages(file: &mut GenesisFile, packages: &[PathBuf], release_key: &[u8; 32]) -> anyhow::Result<()> {
    for path in packages {
        let archive = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let package = swanomaly_pkg::open_any(&archive, release_key)
            .with_context(|| format!("{} does not verify", path.display()))?;
        let (id, version) = (package.manifest.table.id, package.manifest.table.version);
        // A table whose launch version is above the catalogue default (PHY-12 and GEO-08 are version 2: TDD v2 section 9, ADR 0120 and 0121) is registered
        // at its package's version: the genesis file is edited here, before any block; nothing of consensus changes.
        let entry = file.tables.iter_mut().find(|t| t.table_id == id && t.version <= version).with_context(|| {
            format!("{}: no table {id} at version {version} or below in the genesis", path.display())
        })?;
        if entry.version != version {
            println!("table {id}: registered at version {version} (catalogue default {})", entry.version);
            entry.version = version;
        }
        entry.package_hash = hex::encode(swanomaly_pkg::package_hash(&archive));
        entry.manifest_hash = hex::encode(package.manifest_hash());
        println!("table {id} v{version}: package {}", entry.package_hash);
    }
    Ok(())
}

fn read_genesis(path: &PathBuf) -> anyhow::Result<genesis::GenesisConfig> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str::<GenesisFile>(&text).context("parsing the genesis file")?.to_config()
}

#[tokio::main]
#[allow(clippy::too_many_lines, reason = "one flat arm per subcommand")]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    init_logs(matches!(cli.command, Cmd::Run { supervised: true, .. }));
    match cli.command {
        #[cfg(feature = "devnet")]
        Cmd::Devnet { net, block_time, block_time_ms, no_produce, leave_to_miners, schedule_time, genesis: file } => {
            let keys = DevnetKeys::derive()?;
            let config = match &file {
                Some(path) => {
                    let config = read_genesis(path)?;
                    let devnet = keys.genesis_config()?;
                    if config.network != devnet.network || config.dev_fund_policy != devnet.dev_fund_policy {
                        anyhow::bail!("{} is not built on the devnet keys (network, founder policy)", path.display());
                    }
                    config
                }
                None => keys.launch_genesis_config()?,
            };
            let genesis = genesis::build(&config)?;
            tracing::info!(genesis = %hex::encode(genesis.hash), "devnet genesis");
            let every =
                block_time_ms.map_or(Duration::from_secs(block_time.max(1)), |ms| Duration::from_millis(ms.max(10)));
            let produce_every = (!no_produce).then_some(every);
            service::run(NodeConfig {
                data_dir: net.data_dir,
                genesis: Some(genesis),
                rpc: net.rpc,
                grpc: net.grpc,
                trusted_proxies: swanomaly_rpc::TrustedProxies::parse(&net.trusted_proxies)?,
                metrics: net.metrics,
                dns_seeds: (!net.dns_seeds.is_empty()).then_some(net.dns_seeds),
                asmap: net.asmap,
                fast_sync: net.fast_sync,
                snapshot_interval: net.snapshot_interval,
                p2p_listen: net.p2p,
                max_inbound: net.max_inbound,
                single_link: false,
                mesh_publish: net.mesh_publish,
                help: help_of(net.upnp, net.announce_port, None),
                serve_limit_mb_per_hour: net.serve_limit_mb_per_hour,
                bootnodes: with_entry_list(net.bootnodes, net.entry_list.as_deref()),
                reorg_guard: net.reorg_guard,
                real_data_dir: net.real_data_dir,
                mine_while_behind: net.mine_while_behind,
                prune: net.prune,
                devnet: Some(std::sync::Arc::new(keys)),
                produce_every,
                leave_to_miners,
                schedule_time,
            })
            .await
        }
        Cmd::Init { data_dir, genesis: path } => {
            let g = genesis::build(&read_genesis(&path)?)?;
            std::fs::create_dir_all(&data_dir)?;
            let node = service::Node::open(&data_dir, Some(&g))?;
            println!("initialised {} at genesis {}", data_dir.display(), hex::encode(node.chain.genesis_hash()));
            Ok(())
        }
        Cmd::Run { net, supervised } => {
            let config = NodeConfig {
                data_dir: net.data_dir,
                genesis: None,
                rpc: net.rpc,
                grpc: net.grpc,
                trusted_proxies: swanomaly_rpc::TrustedProxies::parse(&net.trusted_proxies)?,
                metrics: net.metrics,
                dns_seeds: (!net.dns_seeds.is_empty()).then_some(net.dns_seeds),
                asmap: net.asmap,
                fast_sync: net.fast_sync,
                snapshot_interval: net.snapshot_interval,
                p2p_listen: net.p2p,
                max_inbound: net.max_inbound,
                single_link: supervised,
                mesh_publish: net.mesh_publish,
                help: help_of(net.upnp, net.announce_port, supervised.then(reach_to_standard_output)),
                serve_limit_mb_per_hour: net.serve_limit_mb_per_hour,
                bootnodes: with_entry_list(net.bootnodes, net.entry_list.as_deref()),
                reorg_guard: net.reorg_guard,
                real_data_dir: net.real_data_dir,
                mine_while_behind: net.mine_while_behind,
                prune: net.prune,
                devnet: None,
                produce_every: None,
                leave_to_miners: Vec::new(),
                schedule_time: false,
            };
            if supervised { run_supervised(config).await } else { service::run(config).await }
        }
        Cmd::SnapshotVerify { file } => {
            let snap = swanomaly_node::snapshot::Snapshot::read(&file)?;
            snap.verify()?;
            println!(
                "snapshot of block {} at height {} matches state root {}",
                hex::encode(snap.block_hash),
                snap.height,
                hex::encode(snap.state_root)
            );
            Ok(())
        }
        Cmd::Genesis { command } => genesis_command(command),
    }
}

/// The boot nodes of the command line followed by those of the signed list, if it verifies. A bad list does not stop the node:
/// the DNS names and the peers it kept still serve.
fn with_entry_list(mut bootnodes: Vec<Multiaddr>, list: Option<&std::path::Path>) -> Vec<Multiaddr> {
    let Some(path) = list else { return bootnodes };
    match swanomaly_node::entry_list::read(path, swanomaly_node::entry_list::MAINNET_KEY) {
        Ok(entries) => {
            tracing::info!(entries = entries.len(), list = %path.display(), "signed list of entry points read");
            bootnodes.extend(entries);
        }
        Err(e) => {
            tracing::error!(list = %path.display(), error = %format!("{e:#}"), "list of entry points refused: not used");
        }
    }
    bootnodes
}

/// Logs go to the standard output, or to the standard error when the standard output carries the status of a supervised node.
fn init_logs(to_stderr: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,libp2p=warn".into());
    let logs = tracing_subscriber::fmt().with_env_filter(filter);
    if to_stderr {
        logs.with_writer(std::io::stderr).with_ansi(false).init();
    } else {
        logs.init();
    }
}

/// The request to be reachable, when one of its two ways was asked for.
fn help_of(upnp: bool, announce_port: Option<u16>, reach: Option<watch::Sender<Reach>>) -> Option<HelpNetwork> {
    (upnp || announce_port.is_some()).then_some(HelpNetwork { upnp, announce_port, reach })
}

/// Writes a `reach state=…` line to the standard output whenever it changes: the supervising program shows it.
fn reach_to_standard_output() -> watch::Sender<Reach> {
    let (reach, mut changes) = watch::channel(Reach::Off);
    tokio::spawn(async move {
        while changes.changed().await.is_ok() {
            let state = changes.borrow_and_update().name();
            let _ = writeln!(std::io::stdout().lock(), "reach state={state}");
        }
    });
    reach
}

/// `run --supervised`: the node stops when its standard input closes, which also happens when the parent dies, so no node is
/// left behind. A closed pipe needs no signal and works the same on every system.
async fn run_supervised(config: NodeConfig) -> anyhow::Result<()> {
    let (closed_tx, closed) = tokio::sync::oneshot::channel::<()>();
    // A plain thread: a blocking read on the runtime would hold the process at exit.
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        let _ = closed_tx.send(());
    });
    let first = SyncStatus { state: SyncState::Syncing, height: 0, best_height: 0, peers: 0 };
    let (status, mut changes) = tokio::sync::watch::channel(first);
    tokio::spawn(async move {
        loop {
            let line = changes.borrow_and_update().line();
            // The parent may be gone: a failed write is not an error here (`println!` would panic).
            let _ = writeln!(std::io::stdout().lock(), "{line}");
            if let Ok(Err(_)) = tokio::time::timeout(std::time::Duration::from_secs(5), changes.changed()).await {
                break;
            }
        }
    });
    let stop = async {
        tokio::select! {
            _ = closed => tracing::info!("the parent closed the standard input: stopping"),
            _ = tokio::signal::ctrl_c() => {}
        }
    };
    service::run_until(config, stop, Some(status)).await
}

/// `genesis set-launch`: the genesis time and the anchoring Bitcoin block (SPEC §6.21).
fn set_launch(path: &PathBuf, timestamp: u64, bitcoin_block_hash: &str, out: &PathBuf) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
    file.set_launch(timestamp, bitcoin_block_hash)?;
    std::fs::write(out, serde_json::to_string_pretty(&file)?)?;
    println!("wrote {}", out.display());
    println!("genesis time {timestamp}, Bitcoin block {}", file.bitcoin_block_hash);
    print_template_todo(&file);
    Ok(())
}

/// `genesis set-difficulty`: the difficulty the chain starts at.
fn set_difficulty(path: &PathBuf, bits: u32, out: &PathBuf) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
    file.set_initial_difficulty(bits)?;
    std::fs::write(out, serde_json::to_string_pretty(&file)?)?;
    println!("wrote {}", out.display());
    println!("initial difficulty {bits} bits");
    print_template_todo(&file);
    Ok(())
}

/// What a genesis template still lacks before it can be signed (ADR 0135).
fn print_template_todo(file: &GenesisFile) {
    let todo = swanomaly_node::genesis_file::launch_template_todo(file);
    if todo.is_empty() {
        println!("nothing missing: run `genesis check` and read the genesis hash");
    } else {
        println!("still to fill before it can be signed:");
        for line in todo {
            println!("  - {line}");
        }
    }
}

/// `swanomaly-node genesis …`.
/// ADR 0144 (D1): says whether the founder policies are 2 of 3 over six distinct hybrid keys. Not a consensus rule, so the genesis is valid either way;
/// the launch script refuses a file that differs, and the `WARNING` lines say why.
fn print_founder_key_report(problems: &[String]) {
    if problems.is_empty() {
        println!("founder keys: six distinct hybrid keys, 2 of 3 for each policy (ADR 0144 D1)");
    }
    for p in problems {
        println!("founder keys WARNING: {p}");
    }
}

#[allow(clippy::too_many_lines, reason = "one match arm per genesis subcommand")]
fn genesis_command(command: GenesisCmd) -> anyhow::Result<()> {
    match command {
        #[cfg(feature = "devnet")]
        GenesisCmd::ExportDevnet { out } => {
            let config = DevnetKeys::derive()?.launch_genesis_config()?;
            std::fs::write(&out, serde_json::to_string_pretty(&GenesisFile::from_config(&config))?)?;
            println!("wrote {}", out.display());
            Ok(())
        }
        GenesisCmd::SetDifficulty { genesis: path, bits, out } => set_difficulty(&path, bits, &out),
        GenesisCmd::AddTessTable { genesis: path, real_data_file, hidden, k, lr_q16, out } => {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
            let data =
                std::fs::read(&real_data_file).with_context(|| format!("reading {}", real_data_file.display()))?;
            file.add_tess_table(&data, hidden, k, lr_q16)?;
            std::fs::write(&out, serde_json::to_string_pretty(&file)?)?;
            println!("wrote {}", out.display());
            println!("table 8010 (SPA-10) added: base weight 0, never drawn, its model trains on every block");
            println!("every node of this genesis must run with --real-data-dir holding 8010.rds");
            Ok(())
        }
        GenesisCmd::SetRealData { genesis: path, real_data_dir, profile, out } => {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
            let profile = profile
                .map(|p| {
                    let t = std::fs::read_to_string(&p).with_context(|| format!("reading {}", p.display()))?;
                    serde_json::from_str::<swanomaly_node::genesis_file::RealProfile>(&t).context("parsing the profile")
                })
                .transpose()?;
            let moved = file.set_real_data(&real_data_dir, profile.as_ref())?;
            std::fs::write(&out, serde_json::to_string_pretty(&file)?)?;
            println!("wrote {}", out.display());
            println!("models on the real-data task: {moved:?}");
            println!("every node and miner of this genesis must run with --real-data-dir on the same files");
            Ok(())
        }
        GenesisCmd::SetAllocations { genesis: path, allocations, out } => {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
            let list =
                std::fs::read_to_string(&allocations).with_context(|| format!("reading {}", allocations.display()))?;
            let list =
                serde_json::from_str(&list).context("parsing the allocations (a JSON array of address and amount)")?;
            let n = file.set_allocations(list)?;
            std::fs::write(&out, serde_json::to_string_pretty(&file)?)?;
            println!("wrote {}: {n} allocations; run `genesis check` on it", out.display());
            Ok(())
        }
        GenesisCmd::SetFounderPayout { genesis: path, address, out } => {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
            file.set_founder_payout(&address)?;
            std::fs::write(&out, serde_json::to_string_pretty(&file)?)?;
            println!(
                "wrote {}: the fund pays {address} (fixed for the life of the chain); run `genesis check` on it",
                out.display()
            );
            Ok(())
        }
        GenesisCmd::SetCalibration { genesis: path, out } => {
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
            let mut missing = Vec::new();
            // ADR 0172: a table that is never drawn has no curve.
            for t in file.tables.iter_mut().filter(|t| t.base_weight > 0) {
                if let Some(end) = swanomaly_node::calibration::reference_curve_max(t.table_id, t.version)
                    && t.cal_max > end
                {
                    println!("{}: ceiling lowered from {} to the end of its curve, {end}", t.code, t.cal_max);
                    t.cal_max = end;
                }
                match swanomaly_node::calibration::reference_commitment(t.table_id, t.version) {
                    Some(c) => t.calibration_commitment = hex::encode(c),
                    None => missing.push(format!("{} v{}", t.code, t.version)),
                }
            }
            std::fs::write(&out, serde_json::to_string_pretty(&file)?)?;
            println!("wrote {}", out.display());
            if !missing.is_empty() {
                println!("no calibrated curve in this build for: {}", missing.join(", "));
            }
            print_template_todo(&file);
            Ok(())
        }
        GenesisCmd::SetPackages { genesis: path, packages, release_key, out } => {
            let key: [u8; 32] = if cfg!(feature = "devnet") && release_key == "devnet" {
                swanomaly_pkg::devnet_release_key().public_key()
            } else {
                hex::decode(&release_key)
                    .ok()
                    .and_then(|b| b.try_into().ok())
                    .context("release key must be 32 bytes of hex")?
            };
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let mut file: GenesisFile = serde_json::from_str(&text).context("parsing the genesis file")?;
            set_packages(&mut file, &packages, &key)?;
            std::fs::write(&out, serde_json::to_string_pretty(&file)?)?;
            // A launch template is not a valid genesis until the calibrations, the time and the anchor are in (ADR 0135):
            // the packages are recorded anyway, and what is still missing is listed, as `fill-committee` does.
            match genesis::build(&file.to_config()?) {
                Ok(g) => println!("wrote {} (genesis {})", out.display(), hex::encode(g.hash)),
                Err(e) => {
                    println!("wrote {} (not yet a valid genesis: {e})", out.display());
                    print_template_todo(&file);
                }
            }
            Ok(())
        }
        GenesisCmd::ExportLaunch { network, founder_keys, out } => {
            let network = match network.as_str() {
                "testnet" => swanomaly_primitives::Network::Testnet,
                "mainnet" => swanomaly_primitives::Network::Mainnet,
                other => anyhow::bail!("network must be testnet or mainnet, not `{other}`"),
            };
            let text = std::fs::read_to_string(&founder_keys)
                .with_context(|| format!("reading {}", founder_keys.display()))?;
            let keys: swanomaly_node::genesis_file::FounderKeys =
                serde_json::from_str(&text).context("parsing the founder keys")?;
            let file = GenesisFile::launch_template(network, &keys)?;
            std::fs::write(&out, serde_json::to_string_pretty(&file)?)?;
            println!("wrote {} ({} tables, all at the same base weight)", out.display(), file.tables.len());
            println!("still to fill before it can be signed:");
            for line in swanomaly_node::genesis_file::launch_template_todo(&file) {
                println!("  - {line}");
            }
            print_founder_key_report(&file.founder_key_problems()?);
            Ok(())
        }
        GenesisCmd::SetLaunch { genesis: path, timestamp, bitcoin_block_hash, out } => {
            set_launch(&path, timestamp, &bitcoin_block_hash, &out)
        }
        GenesisCmd::Check { file, real_data_dir } => {
            let config = read_genesis(&file)?;
            let declared: GenesisFile = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
            let ceiling = declared.curve_ceiling_problems();
            if !ceiling.is_empty() {
                for p in &ceiling {
                    println!("calibration ceiling: {p}");
                }
                anyhow::bail!(
                    "{} table(s) have a ceiling above their calibrated curve; run `genesis set-calibration` to lower it",
                    ceiling.len()
                );
            }
            let commitments = declared.commitment_problems();
            if !commitments.is_empty() {
                for p in &commitments {
                    println!("calibration commitment: {p}");
                }
                anyhow::bail!(
                    "{} table(s) do not match this build (ADR 0167): build the release from the tagged source, or run `genesis set-calibration`",
                    commitments.len()
                );
            }
            let problems = declared.real_data_problems(real_data_dir.as_deref());
            if !problems.is_empty() {
                for p in &problems {
                    println!("real data: {p}");
                }
                anyhow::bail!(
                    "the real-data declaration of this genesis is not consistent ({} problem(s))",
                    problems.len()
                );
            }
            if declared.training.as_ref().is_some_and(|t| !t.real_data.is_empty()) {
                println!(
                    "real data: {} table(s) on their pinned file{}",
                    declared.training.as_ref().map_or(0, |t| t.real_data.len()),
                    if real_data_dir.is_some() {
                        ", files checked"
                    } else {
                        " (pass --real-data-dir to check the files)"
                    }
                );
            }
            // ADR 0132: the share of every family is published with the genesis. The 2-8% band holds
            // for the full catalogue only, so it is flagged only there.
            let full = genesis::is_full_catalogue(&config.tables);
            let outside = family_band_violations(&config.tables);
            for f in family_shares(&config.tables) {
                let flag =
                    if full && outside.iter().any(|o| o.family == f.family) { " (outside the 2-8% band)" } else { "" };
                println!("family {} holds {}.{:02}% of base weight{flag}", f.family.code(), f.bps / 100, f.bps % 100);
            }
            if !full {
                // ADR 0135: a launch set gives every table the same weight; say so, or say where it differs. ADR 0172: a training-only
                // model table is not drawn, so it is listed apart.
                let (apart, drawn): (Vec<_>, Vec<_>) =
                    config.tables.iter().cloned().partition(|t| genesis::is_training_only(t, &config.training));
                if genesis::weights_are_equal(&drawn) {
                    println!("launch set: {} tables, all with the same base weight", drawn.len());
                } else {
                    println!(
                        "launch set: {} tables, base weights DIFFER (ADR 0135 asks for equal weights)",
                        drawn.len()
                    );
                }
                for t in apart {
                    println!(
                        "training-only table {} ({}): base weight 0, never drawn, trained on every block (ADR 0172)",
                        String::from_utf8_lossy(&t.code),
                        t.public_name
                    );
                }
            }
            print_founder_key_report(&swanomaly_node::genesis_file::founder_key_problems(
                &config.dev_fund_policy,
                &config.table_council_policy,
            ));
            println!("{}", declared.founder_payout_line()?);
            let g = genesis::build(&config)?;
            println!(
                "genesis {} valid for {:?}, state root {}",
                hex::encode(g.hash),
                config.network,
                hex::encode(g.block.header.state_root)
            );
            Ok(())
        }
    }
}
