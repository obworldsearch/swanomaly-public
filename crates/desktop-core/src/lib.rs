//! Core of the miner desktop app (§17.3, ADR 0043), without any GUI: configuration, wallet and
//! vault, chain reads, miner control, logs, and [`App::dispatch`], the one entry point the Tauri
//! shell and the development bridge call with a command name and JSON arguments.

pub mod autostart;
pub mod chain;
pub mod devices;
pub mod hardware;
pub mod instance;
pub mod link;
mod science;
pub mod update_guard;
pub mod vault;
pub mod wallet;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use swanomaly_crypto::ed25519::KeyPair;
use swanomaly_miner::node::{self, LocalNode, NodeSettings, NodeState, NodeStatus};
use swanomaly_miner::{MinerStatus, Settings, StatusCell};
use swanomaly_primitives::{Address, Network};
use tokio::sync::oneshot;

use crate::chain::Api;
use crate::vault::SecretStore;

/// Power profile: how many cores mine (product setting, ADR 0043).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PowerProfile {
    /// A quarter of the cores.
    Quiet,
    /// Half of the cores.
    #[default]
    Balanced,
    /// Every core.
    Max,
}

impl PowerProfile {
    /// Worker threads for `cores` logical cores (at least one).
    #[must_use]
    pub fn threads(self, cores: usize) -> usize {
        match self {
            PowerProfile::Quiet => cores / 4,
            PowerProfile::Balanced => cores / 2,
            PowerProfile::Max => cores,
        }
        .max(1)
    }
}

/// Device settings of the Devices screen (§17.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSettings {
    /// Whether the processor mines. Off only together with the graphics card: the card then mines alone, and a table it has no engine for
    /// is left to other miners.
    pub cpu_enabled: bool,
    /// Mining pauses above this CPU temperature and resumes 5 °C below it.
    pub cpu_temp_limit_c: u32,
    /// Whether graphics cards mine once a GPU engine exists.
    pub gpu_enabled: bool,
    /// Power limit for the GPU engine, watts.
    pub gpu_power_limit_w: Option<u32>,
    /// Temperature limit for the GPU engine.
    pub gpu_temp_limit_c: u32,
    /// The processor and the cards mine at the same time; otherwise, with both on, each table goes to the faster side.
    pub simultaneous: bool,
    /// Cards turned off: bit `i` for the NVIDIA card of CUDA index `i`. Zero: every card mines.
    pub gpus_off: u32,
    /// Processor threads that mine; zero follows the power profile.
    pub cpu_threads: u32,
}

impl Default for DeviceSettings {
    fn default() -> DeviceSettings {
        DeviceSettings {
            cpu_enabled: true,
            cpu_temp_limit_c: 90,
            gpu_enabled: false,
            gpu_power_limit_w: None,
            gpu_temp_limit_c: 83,
            simultaneous: false,
            gpus_off: 0,
            cpu_threads: 0,
        }
    }
}

impl DeviceSettings {
    /// Processor threads for `cores` logical cores: the number chosen, else the profile's.
    #[must_use]
    pub fn threads(&self, profile: PowerProfile, cores: usize) -> usize {
        match self.cpu_threads {
            0 => profile.threads(cores),
            n => usize::try_from(n).unwrap_or(cores).clamp(1, cores.max(1)),
        }
    }

    /// The cards to mine on among the `found` NVIDIA cards (none found: card 0, whose engine then says why it cannot be used).
    fn cards(&self, found: usize) -> Vec<u32> {
        if !self.gpu_enabled {
            return Vec::new();
        }
        let found = u32::try_from(found.clamp(1, 32)).unwrap_or(1);
        (0..found).filter(|i| self.gpus_off & (1 << i) == 0).collect()
    }

    fn check(&self) -> Result<(), String> {
        if usize::try_from(self.cpu_threads).map_or(true, |n| n > swanomaly_miner::config::max_threads()) {
            return Err("too many processor threads for this computer".into());
        }
        if !self.cpu_enabled && !self.gpu_enabled {
            return Err("turn on the processor or the graphics card: with both off nothing would mine".into());
        }
        if !(50..=100).contains(&self.cpu_temp_limit_c) {
            return Err("the processor temperature limit lies between 50 and 100 °C".into());
        }
        if !(50..=95).contains(&self.gpu_temp_limit_c) {
            return Err("the graphics-card temperature limit lies between 50 and 95 °C".into());
        }
        if self.gpu_power_limit_w.is_some_and(|w| !(30..=600).contains(&w)) {
            return Err("the power limit lies between 30 and 600 W".into());
        }
        Ok(())
    }
}

/// The port of "Help the network" unless the user picks another: the peer-to-peer port of the mainnet.
const HELP_PORT: u16 = 18_600;

/// How often the thermal guard reads the CPU temperature.
const GUARD_EVERY: Duration = Duration::from_secs(5);
/// How long after the app's own node stopped it is started again; tripled after each try, up to [`RESTART_MAX`].
const RESTART_AFTER: Duration = Duration::from_secs(60);
/// The longest such pause.
const RESTART_MAX: Duration = Duration::from_mins(30);

/// Saved settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools, reason = "independent switches the user sets")]
pub struct AppConfig {
    /// Network: devnet, testnet, or mainnet once its launch values are set.
    pub network: String,
    /// Node gRPC endpoint.
    pub node: String,
    /// Run a full node on this computer and mine on it (solo only); `node` stands in while it cannot mine. On by default
    /// when the download carries the node and the computer has room for it ([`hardware`]).
    pub local_node: bool,
    /// "Help the network": let other nodes connect to the node on this computer. Off unless the user turns it on.
    pub help_network: bool,
    /// The user forwards the port on the router by hand; otherwise the app asks the router (`UPnP`).
    pub help_manual: bool,
    /// The one port opened, TCP and UDP.
    pub help_port: u16,
    /// Nodes accepted from outside at once.
    pub help_max_peers: u32,
    /// Ceiling on what is served to them, MB per hour.
    pub help_upload_mb: u32,
    /// When Windows starts the app, resume mining if it was on as the computer stopped. Off unless the user ticks it: starting
    /// the app with Windows does not by itself start mining.
    pub mine_at_sign_in: bool,
    /// Public API endpoint (balance, history, broadcast).
    pub api: String,
    /// Primary wallet address, once a wallet exists (shown while locked): the hybrid (version 0x01) address of the account
    /// (ADR 0144, decision D4). A wallet saved before the hybrid default holds its classical address here until the first
    /// unlock, which moves it to the hybrid address.
    pub wallet_address: Option<String>,
    /// The classical (version 0x00) address of the same account, so funds on it stay visible while the wallet is locked.
    pub classical_address: Option<String>,
    /// Payout address for "payout address only" (pools), instead of a wallet.
    pub payout_address: Option<String>,
    /// Address of the pool the miner works for (pool mode: `node` is then the pool's endpoint and the payout address is the
    /// worker's own). `None` mines solo.
    pub pool: Option<String>,
    /// Power profile.
    pub power: PowerProfile,
    /// Theme: ink or parchment.
    pub theme: String,
    /// Whether onboarding finished (risk notice acknowledged).
    pub onboarded: bool,
    /// Last benchmark, attempts per second.
    pub benchmark: Option<u64>,
    /// Device settings.
    pub devices: DeviceSettings,
}

impl Default for AppConfig {
    fn default() -> AppConfig {
        AppConfig {
            network: "devnet".into(),
            node: "http://127.0.0.1:28546".into(),
            local_node: false,
            help_network: false,
            help_manual: false,
            help_port: HELP_PORT,
            help_max_peers: 16,
            help_upload_mb: 200,
            mine_at_sign_in: false,
            api: "http://127.0.0.1:38550".into(),
            wallet_address: None,
            classical_address: None,
            payout_address: None,
            pool: None,
            power: PowerProfile::Balanced,
            theme: "ink".into(),
            onboarded: false,
            benchmark: None,
            devices: DeviceSettings::default(),
        }
    }
}

/// The public testnet, now closed: its endpoints and the sources of its signed table packages.
pub const TESTNET_NODE: &str = "https://node-us-central.swanomaly.org";
/// The public API of the public testnet.
pub const TESTNET_API: &str = "https://api.swanomaly.org";
/// Where the public testnet serves its signed table packages.
pub const TESTNET_PACKAGES: &str = "https://swanomaly.org/packages";
/// The public key (hex) the testnet packages are signed with. A public key, not a secret.
pub const TESTNET_RELEASE_KEY: &str = "26d5646af248c59231e3d1645289897bd78a7d75862bdbc88855bcb02fd84bf1";

use swanomaly_miner::launch::{
    LAG_CHECK_EVERY, RECONNECT_PAUSE, left_behind, mainnet_nodes, node_to_dial, nodes_to_try, pool_unreachable,
    reconnect_pause, run_seed,
};
/// The public mainnet's addresses and package key: one place for the app and the command-line miner.
pub use swanomaly_miner::launch::{MAINNET_API, MAINNET_NODE, MAINNET_PACKAGES, MAINNET_RELEASE_KEY};

/// What the mainnet still lacks in this build, in plain words; empty when the app can join the mainnet. The coin type (D-13) is held by
/// `Network::coin_type`; the rest are the launch values above. An app that joined the mainnet with one of them missing would mine nothing or
/// derive the wrong addresses, so the network is refused until all are set.
#[must_use]
pub fn mainnet_missing() -> Vec<&'static str> {
    let mut missing = Vec::new();
    if Network::Mainnet.coin_type().is_none() {
        missing.push("the SLIP-0044 coin type");
    }
    if MAINNET_NODE.is_none() {
        missing.push("the node address");
    }
    if MAINNET_API.is_none() {
        missing.push("the public API address");
    }
    if MAINNET_PACKAGES.is_none() {
        missing.push("the package address");
    }
    if MAINNET_RELEASE_KEY.is_none_or(|k| key_from_hex(k).is_none()) {
        missing.push("the release key");
    }
    missing
}

/// Reads a 32-byte key written in hex.
fn key_from_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

impl AppConfig {
    /// The settings of a fresh install that joins the public testnet.
    #[must_use]
    pub fn public_testnet() -> AppConfig {
        AppConfig {
            network: "testnet".into(),
            node: TESTNET_NODE.into(),
            api: TESTNET_API.into(),
            ..AppConfig::default()
        }
    }

    /// The settings of a fresh install that joins the public mainnet; `None` while a launch value is missing ([`mainnet_missing`]).
    #[must_use]
    pub fn public_mainnet() -> Option<AppConfig> {
        if !mainnet_missing().is_empty() {
            return None;
        }
        Some(AppConfig {
            network: "mainnet".into(),
            node: MAINNET_NODE?.into(),
            api: MAINNET_API?.into(),
            ..AppConfig::default()
        })
    }

    /// The settings of a first run: always the mainnet, also when a launch value is still missing (the app then says what is missing
    /// and never falls back to the testnet, which is closed). A download that carries a test network starts with its own node.
    #[must_use]
    pub fn first_run(network_dir: &std::path::Path) -> AppConfig {
        let mainnet = AppConfig::public_mainnet().unwrap_or_else(|| AppConfig {
            network: "mainnet".into(),
            node: String::new(),
            api: String::new(),
            ..AppConfig::default()
        });
        AppConfig { local_node: network_dir.join("genesis.json").is_file(), ..mainnet }
    }

    /// These first-run settings on a computer measured as `hw`: its own node stays off where there is no room for it.
    #[must_use]
    pub fn fitted(self, hw: hardware::Hardware) -> AppConfig {
        AppConfig { local_node: self.local_node && hw.runs_a_node(), ..self }
    }

    /// [`AppConfig::fitted`] for this computer, measured only when the settings ask for the own node; `dir` holds the app's data.
    fn fitted_to(self, dir: &std::path::Path) -> AppConfig {
        if self.local_node { self.fitted(hardware::Hardware::measure(dir)) } else { self }
    }

    /// Saved settings that still point at the closed public testnet, taken to the mainnet once it is open (`mainnet`); any other
    /// settings are kept. The testnet wallet stays in the keychain under its network; the addresses of the settings are cleared,
    /// so the app asks for the wallet again.
    #[must_use]
    pub fn leave_closed_testnet(self, mainnet: Option<AppConfig>) -> AppConfig {
        match mainnet {
            Some(m) if self.network == "testnet" && self.node == TESTNET_NODE => AppConfig {
                power: self.power,
                theme: self.theme,
                benchmark: self.benchmark,
                devices: self.devices,
                ..m
            },
            _ => self,
        }
    }

    /// The configured network.
    ///
    /// # Errors
    /// A mainnet with launch values still missing, or an unknown name.
    pub fn network(&self) -> Result<Network, String> {
        match self.network.as_str() {
            "devnet" => Ok(Network::Devnet),
            "testnet" => Ok(Network::Testnet),
            "mainnet" => {
                let missing = mainnet_missing();
                if missing.is_empty() {
                    Ok(Network::Mainnet)
                } else {
                    Err(format!("the mainnet is not open in this build: {} not set yet", missing.join(", ")))
                }
            }
            other => Err(format!("unknown network {other}")),
        }
    }
}

/// Recent log lines (Diagnostics). The miner never logs outcomes (§12.5).
#[derive(Clone, Default)]
pub struct LogBuffer(Arc<Mutex<VecDeque<String>>>);

const LOG_LINES: usize = 1_000;

impl LogBuffer {
    /// The buffered lines, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().map_or_default(|l| l.iter().cloned().collect())
    }

    /// Appends a line.
    pub fn push(&self, line: String) {
        if let Ok(mut l) = self.0.lock() {
            if l.len() >= LOG_LINES {
                l.pop_front();
            }
            l.push_back(line);
        }
    }
}

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        for line in String::from_utf8_lossy(buf).lines().filter(|l| !l.trim().is_empty()) {
            self.push(line.to_owned());
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;
    fn make_writer(&'a self) -> LogBuffer {
        self.clone()
    }
}

/// The local node while mining runs on it.
type LocalNodeCell = Arc<Mutex<Option<NodeWatch>>>;

/// What the screens follow of a running local node.
struct NodeWatch {
    figures: tokio::sync::watch::Receiver<NodeStatus>,
    endpoint: String,
    reach: tokio::sync::watch::Receiver<String>,
}

/// The node on this computer as the screens show it.
#[derive(Debug, Clone, Serialize)]
pub struct LocalNodeView {
    /// Its sync figures.
    #[serde(flatten)]
    pub figures: NodeStatus,
    /// Mining goes through the remote node meanwhile.
    pub fallback: bool,
    /// With "Help the network": where the request to be reachable stands (`searching`, `no_router`, `shared_address`,
    /// `opened`, `confirmed`, `closed`); empty otherwise.
    pub reach: String,
}

/// The `network` directory shipped with the app (`SWANOMALY_NETWORK_DIR` overrides it for tests).
#[must_use]
pub fn network_dir() -> PathBuf {
    std::env::var_os("SWANOMALY_NETWORK_DIR").map_or_else(node::default_network_dir, PathBuf::from)
}

/// How the app starts a local node: the node program and the `network` directory are shipped next to the app, the database lives
/// in the app's data directory.
fn local_node_settings(dir: &std::path::Path, c: &AppConfig) -> NodeSettings {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    NodeSettings {
        binary: var("SWANOMALY_NODE_BIN").unwrap_or_else(node::default_binary),
        network_dir: network_dir(),
        data_dir: dir.join("node"),
        peers: Vec::new(),
        // The app's node accepts no connection from another computer (and so raises no firewall question): it listens on this
        // computer only, which its outgoing connections do not depend on.
        listen: Some("/ip4/127.0.0.1/tcp/0".to_owned()),
        prune: true,
        fast_sync: None,
        genesis_hash: None,
        help: c.help_network.then_some(node::HelpSettings {
            upnp: !c.help_manual,
            port: c.help_port,
            max_peers: c.help_max_peers,
            upload_mb_per_hour: c.help_upload_mb,
        }),
    }
}

/// The settings that change how the node meets the network.
fn help_of(c: &AppConfig) -> (bool, bool, u16, u32, u32) {
    (c.help_network && c.local_node, c.help_manual, c.help_port, c.help_max_peers, c.help_upload_mb)
}

/// Starts the local node and makes it visible to the screens.
async fn start_local_node(settings: NodeSettings, cell: &LocalNodeCell) -> Result<LocalNode, String> {
    let local = blocking(move || LocalNode::start(&settings).map_err(|e| format!("{e:#}"))).await?;
    if let Ok(mut c) = cell.lock() {
        *c = Some(NodeWatch { figures: local.status(), endpoint: local.endpoint().to_owned(), reach: local.reach() });
    }
    Ok(local)
}

/// Completes `after` the node has ended; without a node (it did not start), `after` now.
async fn node_ended(figures: Option<tokio::sync::watch::Receiver<NodeStatus>>, after: Duration) {
    if let Some(mut figures) = figures {
        while figures.borrow_and_update().state != NodeState::Stopped {
            if figures.changed().await.is_err() {
                break;
            }
        }
    }
    tokio::time::sleep(after).await;
}

/// Stops the local node, if one runs, and takes it off the screens.
async fn close_local_node(local: Option<LocalNode>, cell: &LocalNodeCell) {
    if let Some(mut n) = local {
        let _ = tokio::task::spawn_blocking(move || n.stop()).await;
    }
    if let Ok(mut c) = cell.lock() {
        *c = None;
    }
}

struct Running {
    stop: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

/// The app state behind the commands.
pub struct App {
    dir: PathBuf,
    secrets: SecretStore,
    config: Arc<Mutex<AppConfig>>,
    key: Mutex<Option<zeroize::Zeroizing<[u8; 32]>>>,
    status: StatusCell,
    miner: Arc<Mutex<Option<Running>>>,
    logs: LogBuffer,
    local_node: LocalNodeCell,
    /// Mining goes through the remote node although the app is set to run its own.
    on_remote: Arc<AtomicBool>,
    heat_paused: Arc<AtomicBool>,
    temp_limit: Arc<AtomicU32>,
    /// What the running miner uses, for the optional scientific computing to stay out of its way.
    mining_use: Arc<Mutex<science::MiningUse>>,
    /// A benchmark is under way.
    measuring: Arc<AtomicBool>,
    /// Optional volunteer scientific computing; off unless the user turned it on.
    science: swanomaly_science::Science,
}

/// Present in the data folder while the user wants mining on (see [`App::resume_mining`]).
const RESUME_FILE: &str = "resume-mining";

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn arg<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| format!("bad arguments: {e}"))
}

/// The conversion phase of `address` from the public API (its flag and its own transactions).
fn quantum_phase(api: &Api, address: &str, account: &chain::Account) -> anyhow::Result<wallet::ConversionPhase> {
    if !account.multisig {
        return Ok(wallet::ConversionPhase::None);
    }
    let history = api.history(address)?;
    let sent: Vec<(&str, u64)> =
        history.iter().filter(|t| t.sender == address).map(|t| (t.kind.as_str(), t.nonce)).collect();
    Ok(wallet::conversion_phase(true, &sent))
}

/// The primary (hybrid) and the classical address of an account secret.
fn wallet_addresses(secret: &[u8; 32], network: Network) -> Result<(String, String), String> {
    let hybrid = wallet::hybrid_address_of(secret, network).map_err(err)?;
    let classical = wallet::address_of(&KeyPair::from_secret(secret), network).map_err(err)?;
    Ok((hybrid, classical))
}

/// Appends the array `key` of `other` to the one of `into`, newest first by height.
fn merge_lists(into: &mut Value, other: &Value, key: &str) {
    if let (Some(a), Some(b)) =
        (into.get_mut(key).and_then(Value::as_array_mut), other.get(key).and_then(Value::as_array))
    {
        a.extend(b.iter().cloned());
        a.sort_by_key(|v| std::cmp::Reverse(v.get("height").and_then(Value::as_u64).unwrap_or(0)));
    }
}

/// Appends the transactions of `other` to `into`, newest first, each id once (a payment between the two accounts shows once).
fn merge_arrays(into: &mut Value, other: &Value) {
    if let (Some(a), Some(b)) = (into.as_array_mut(), other.as_array()) {
        for tx in b {
            if !a.iter().any(|t| t.get("id") == tx.get("id")) {
                a.push(tx.clone());
            }
        }
        a.sort_by_key(|v| std::cmp::Reverse(v.get("height").and_then(Value::as_u64).unwrap_or(0)));
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(err)?
}

/// Logical cores.
#[must_use]
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

#[derive(Deserialize)]
struct Secret {
    phrase: String,
    password: String,
}

#[derive(Deserialize)]
struct Password {
    password: String,
}

#[derive(Deserialize)]
struct LinkArgs {
    mainnet_address: String,
    /// The testnet address that earned the points: this wallet's hybrid or classical address. Default: the payout address, else the primary one.
    testnet_address: Option<String>,
}

#[derive(Deserialize)]
struct Payout {
    address: String,
}

#[derive(Deserialize)]
struct Transfer {
    to: String,
    /// Cygnets, as a decimal string (no float on either side).
    amount: String,
    #[serde(default)]
    memo: String,
    /// The account that pays: the hybrid account unless the user chose the classical one in Advanced.
    #[serde(default)]
    from: wallet::AccountKind,
}

#[derive(Deserialize)]
struct Bench {
    seconds: u64,
}

#[derive(Deserialize)]
struct ExportFile {
    name: String,
    text: Option<String>,
    base64: Option<String>,
}

/// Where exports go: the user's Downloads folder when it exists, else `exports` in the data folder.
fn export_dir(data: &std::path::Path) -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    match home.map(|h| h.join("Downloads")) {
        Some(d) if d.is_dir() => d,
        _ => data.join("exports"),
    }
}

/// A file name the export may use: letters, digits, dot, dash, underscore; a known extension.
fn export_name(name: &str) -> Result<&str, String> {
    let ok_chars =
        !name.is_empty() && name.len() <= 120 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    let ext_ok = [".csv", ".svg", ".png", ".json"].iter().any(|e| name.ends_with(e));
    if ok_chars && ext_ok && !name.starts_with('.') { Ok(name) } else { Err("not an allowed export file name".into()) }
}

/// Writes `bytes` to `dir/name`, adding -1, -2… before the extension rather than overwrite.
fn write_new(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(err)?;
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    for i in 0..1_000 {
        let candidate = if i == 0 { dir.join(name) } else { dir.join(format!("{stem}-{i}.{ext}")) };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(mut f) => {
                std::io::Write::write_all(&mut f, bytes).map_err(err)?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(err(e)),
        }
    }
    Err("too many files with this name".into())
}

fn cpu_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(devices::cpu_name)
}

impl App {
    /// The app with its data directory and secret store.
    #[must_use]
    pub fn new(dir: PathBuf, secrets: SecretStore, logs: LogBuffer) -> App {
        App::with_default(dir, secrets, logs, AppConfig::default())
    }

    /// Like [`App::new`], with the settings a first run starts from (the app passes [`AppConfig::first_run`]).
    #[must_use]
    pub fn with_default(dir: PathBuf, secrets: SecretStore, logs: LogBuffer, first_run: AppConfig) -> App {
        let saved: Option<AppConfig> =
            std::fs::read_to_string(dir.join("config.json")).ok().and_then(|j| serde_json::from_str(&j).ok());
        // The own node is a default of a first run (and of the move off the closed testnet), never forced on saved settings.
        let config = match saved {
            None => first_run.fitted_to(&dir),
            Some(c) if c.network == "testnet" && c.node == TESTNET_NODE => {
                let mainnet = AppConfig::public_mainnet()
                    .map(|m| AppConfig { local_node: first_run.local_node, ..m }.fitted_to(&dir));
                c.leave_closed_testnet(mainnet)
            }
            Some(c) => c,
        };
        let limit = config.devices.cpu_temp_limit_c;
        let config = Arc::new(Mutex::new(config));
        let miner: Arc<Mutex<Option<Running>>> = Arc::new(Mutex::new(None));
        let heat_paused = Arc::new(AtomicBool::new(false));
        let temp_limit = Arc::new(AtomicU32::new(limit));
        let mining_use = Arc::new(Mutex::new(science::MiningUse::default()));
        let measuring = Arc::new(AtomicBool::new(false));
        let science = science::start(
            dir.clone(),
            science::Watched {
                miner: Arc::clone(&miner),
                mining_use: Arc::clone(&mining_use),
                measuring: Arc::clone(&measuring),
                heat_paused: Arc::clone(&heat_paused),
                temp_limit: Arc::clone(&temp_limit),
            },
        );
        App {
            dir,
            secrets,
            config,
            key: Mutex::new(None),
            status: Arc::new(Mutex::new(MinerStatus::default())),
            miner,
            logs,
            local_node: Arc::new(Mutex::new(None)),
            on_remote: Arc::new(AtomicBool::new(false)),
            heat_paused,
            temp_limit,
            mining_use,
            measuring,
            science,
        }
    }

    fn config(&self) -> AppConfig {
        self.config.lock().map_or_default(|c| c.clone())
    }

    fn save_config(&self, c: AppConfig) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(err)?;
        std::fs::write(self.dir.join("config.json"), serde_json::to_vec_pretty(&c).map_err(err)?).map_err(err)?;
        *self.config.lock().map_err(err)? = c;
        Ok(())
    }

    fn unlocked_secret(&self) -> Result<zeroize::Zeroizing<[u8; 32]>, String> {
        let key = self.key.lock().map_err(err)?;
        key.as_ref().map(|k| zeroize::Zeroizing::new(**k)).ok_or_else(|| "the wallet is locked".to_owned())
    }

    /// The miner status.
    #[must_use]
    pub fn miner_status(&self) -> MinerStatus {
        self.status.lock().map_or_default(|s| s.clone())
    }

    /// The figures of the local node, while mining runs on one.
    #[must_use]
    pub fn local_node_status(&self) -> Option<LocalNodeView> {
        let fallback = self.on_remote.load(Ordering::Relaxed);
        let running = self.local_node.lock().ok()?.as_ref().map(|n| (*n.figures.borrow(), n.reach.borrow().clone()));
        // A node that could not be started is still said while the remote one stands in for it.
        let stopped = NodeStatus { state: NodeState::Stopped, height: 0, best_height: 0, peers: 0 };
        running.or_else(|| fallback.then(|| (stopped, String::new()))).map(|(figures, reach)| LocalNodeView {
            figures,
            fallback,
            reach,
        })
    }

    fn state(&self) -> Result<Value, String> {
        let c = self.config();
        let has_vault = self.secrets.load(&c.network).map_err(err)?.is_some();
        let unlocked = self.key.lock().map_err(err)?.is_some();
        Ok(json!({
            "config": c,
            "start_with_windows": autostart::enabled(),
            "wallet": {
                "exists": has_vault,
                "unlocked": unlocked,
                "address": c.wallet_address,
                "classical_address": c.classical_address,
                "payout_only": c.payout_address,
            },
            "miner": self.miner_status(),
            "local_node": self.local_node_status(),
            // The download carries a node and its network: the screens offer to run it.
            "own_node_available": network_dir().join("genesis.json").is_file(),
            "cores": cores(),
            "test_network": node::is_test_network(&network_dir()),
            // What the Network screen needs to offer the mainnet: open only when every launch value is set, never half-way.
            "mainnet": {
                "open": mainnet_missing().is_empty(),
                "missing": mainnet_missing(),
                "node": MAINNET_NODE,
                "api": MAINNET_API,
            },
        }))
    }

    async fn store_wallet(&self, s: Secret) -> Result<Value, String> {
        let mut c = self.config();
        let network = c.network()?;
        if !wallet::is_phrase(&s.phrase) {
            return Err(wallet::WalletError::BadPhrase.to_string());
        }
        let phrase = wallet::normalise(&s.phrase);
        let secret = wallet::account_secret(&phrase, network, 0).map_err(err)?;
        let (address, classical) = wallet_addresses(&secret, network)?;
        let record = blocking(move || vault::seal(&phrase, &s.password).map_err(err)).await?;
        self.secrets.save(&c.network, &record).map_err(err)?;
        c.wallet_address = Some(address.clone());
        c.classical_address = Some(classical);
        c.payout_address = None;
        self.save_config(c)?;
        *self.key.lock().map_err(err)? = Some(secret);
        self.logs.push(format!("wallet stored for {address}"));
        self.state()
    }

    async fn open_vault(&self, password: String) -> Result<zeroize::Zeroizing<String>, String> {
        let c = self.config();
        let record = self.secrets.load(&c.network).map_err(err)?.ok_or("no wallet on this device")?;
        blocking(move || vault::open(&record, &password).map_err(err)).await
    }

    /// Resumes mining after Windows started the app ([`autostart::ARG`]), when the user asked for it
    /// ([`AppConfig::mine_at_sign_in`]) and it was on as the app last closed. The network may not be up yet right after signing
    /// in: this run keeps trying instead of stopping at the first failure.
    ///
    /// # Errors
    /// Mining was on and cannot be started (no payout address any more, a setting refused).
    pub fn resume_mining(&self) -> Result<(), String> {
        if self.config().mine_at_sign_in && self.dir.join(RESUME_FILE).exists() {
            self.logs.push("started with Windows: resuming mining".into());
            self.run_miner(true)?;
        }
        Ok(())
    }

    fn start_miner(&self) -> Result<Value, String> {
        self.run_miner(false)
    }

    /// Starts mining; `resumed`: started by the app itself after a sign-in, not by the user now.
    #[allow(clippy::too_many_lines, reason = "the settings and the loop of one miner, read together")]
    fn run_miner(&self, resumed: bool) -> Result<Value, String> {
        let mut slot = self.miner.lock().map_err(err)?;
        if slot.as_ref().is_some_and(|r| !r.task.is_finished()) {
            return self.state();
        }
        let c = self.config();
        let network = c.network()?;
        let payout = c
            .payout_address
            .clone()
            .or_else(|| c.wallet_address.clone())
            .ok_or("set up a wallet or a payout address first")?;
        if c.local_node && c.pool.is_some() {
            return Err("a pool gives the work itself: turn off the local node to mine for a pool".into());
        }
        // The own node, with the public one standing in while it cannot mine.
        let wants_own = c.local_node;
        let local = wants_own.then(|| local_node_settings(&self.dir, &c));
        // A new run counts from zero. A local node takes a while to be ready: the screens must show mining as on, so that it can be stopped.
        if let Ok(mut st) = self.status.lock() {
            *st = MinerStatus { running: wants_own, ..MinerStatus::default() };
        }
        let cfg = c.clone();
        let found = if c.devices.gpu_enabled { nvidia_temperatures().len() } else { 0 };
        let cards = c.devices.cards(found);
        if cards.is_empty() && !c.devices.cpu_enabled {
            return Err("turn on at least one graphics card, or the processor".into());
        }
        let threads = c.devices.threads(c.power, cores());
        // Watched while mining: a card above its limit pauses the miner as a hot processor does.
        let card_guard = CardGuard { cards: cards.clone(), limit_c: c.devices.gpu_temp_limit_c };
        let settings = move || Settings {
            endpoint: cfg.node.clone(),
            payout: payout.clone(),
            threads,
            batch: 8,
            blocks: None,
            cache: swanomaly_miner::default_cache(),
            // On the testnet and the mainnet the engines come from the signed packages (the built-in ones cover few tables).
            sources: match network {
                Network::Testnet => vec![TESTNET_PACKAGES.to_string()],
                Network::Mainnet => {
                    swanomaly_miner::launch::mainnet_package_sources().into_iter().map(str::to_owned).collect()
                }
                Network::Devnet => Vec::new(),
            },
            local_packages: node::bundled_packages(&network_dir()),
            release_key: match network {
                Network::Testnet => key_from_hex(TESTNET_RELEASE_KEY),
                Network::Mainnet => MAINNET_RELEASE_KEY.and_then(key_from_hex),
                Network::Devnet => None,
            },
            builtin: true,
            gpus: cards.clone(),
            gpu_only: !cfg.devices.cpu_enabled,
            simultaneous: cfg.devices.simultaneous && cfg.devices.cpu_enabled,
            pool: cfg.pool.clone(),
        };
        let (stop, stopped) = oneshot::channel::<()>();
        let status = Arc::clone(&self.status);
        let logs = self.logs.clone();
        let heat = Arc::clone(&self.heat_paused);
        let limit = Arc::clone(&self.temp_limit);
        let cell = Arc::clone(&self.local_node);
        let on_remote = Arc::clone(&self.on_remote);
        let task = tokio::spawn(async move {
            let mut stopped = stopped;
            // A node that stops, or does not start, is started again after a growing pause; the public one stands in meanwhile.
            let node_settings = local.clone();
            let mut restart_after = RESTART_AFTER;
            let mut node_started = Instant::now();
            // The local node runs for as long as mining is on, also while mining pauses for heat.
            let mut local_node = match local {
                Some(node_settings) => match start_local_node(node_settings, &cell).await {
                    Ok(n) => Some(n),
                    Err(e) => {
                        logs.push(format!("local node not started: {e}; mining on the remote node"));
                        None
                    }
                },
                None => None,
            };
            let mut pause = RECONNECT_PAUSE;
            let mut connected_once = resumed;
            // The public node of the mainnet has others to fall back on: each new connection goes to the next one.
            let mut attempt = 0usize;
            loop {
                // Thermal guard (§17.3 Devices): wait until the CPU is 5 °C under its limit.
                while devices::too_hot(devices::cpu_temperature(), limit.load(Ordering::Relaxed), true)
                    || card_guard.too_hot(true).await
                {
                    heat.store(true, Ordering::Relaxed);
                    tokio::select! {
                        _ = &mut stopped => {
                            heat.store(false, Ordering::Relaxed);
                            close_local_node(local_node.take(), &cell).await;
                            if let Ok(mut st) = status.lock() {
                                st.running = false;
                            }
                            return;
                        }
                        () = tokio::time::sleep(GUARD_EVERY) => {}
                    }
                }
                heat.store(false, Ordering::Relaxed);
                let by_user = AtomicBool::new(false);
                // The public node of this attempt (with the own node, [`node::mine_with_fallback`] picks the node itself).
                let nodes = mainnet_nodes();
                let dialled = node_to_dial(&nodes, &settings().endpoint, run_seed(), attempt);
                let behind = AtomicBool::new(false);
                let restart = AtomicBool::new(false);
                let figures = local_node.as_ref().map(LocalNode::status);
                let shutdown = async {
                    tokio::select! {
                        _ = &mut stopped => by_user.store(true, Ordering::Relaxed),
                        () = overheat(&limit) => {}
                        () = card_guard.overheat() => {}
                        () = node_ended(figures, restart_after), if wants_own => restart.store(true, Ordering::Relaxed),
                        () = left_behind(&nodes, &dialled, LAG_CHECK_EVERY), if !wants_own => behind.store(true, Ordering::Relaxed),
                    }
                };
                let mined = if wants_own {
                    let endpoint = settings().endpoint;
                    let remote = node::Remote {
                        endpoints: (0..nodes_to_try(&nodes, &endpoint))
                            .map(|a| node_to_dial(&nodes, &endpoint, run_seed(), a))
                            .collect(),
                        genesis_hash: std::fs::read_to_string(network_dir().join("genesis.hash"))
                            .ok()
                            .map(|h| h.trim().to_owned()),
                    };
                    let own = local_node.as_ref().map(LocalNode::own);
                    let (status, on_remote) = (Arc::clone(&status), Arc::clone(&on_remote));
                    Box::pin(node::mine_with_fallback(own, remote, || Ok(settings()), shutdown, status, on_remote))
                        .await
                } else {
                    let mut s = settings();
                    s.endpoint.clone_from(&dialled);
                    Box::pin(swanomaly_miner::mine(s, shutdown, Arc::clone(&status))).await
                };
                if let Err(e) = mined {
                    // Losing a node that was connected (restart, network drop) is retried with a growing pause
                    // (2 s up to 30 s); a failure before the first connection stops the miner with its error, unless it mines for a pool
                    // that cannot be reached: it waits for it.
                    connected_once |= status.lock().is_ok_and(|st| st.network.is_some());
                    attempt += 1;
                    let untried = attempt < nodes_to_try(&nodes, &settings().endpoint);
                    // With the own node, the lost links are handled inside: an error that reaches this point is not one of them.
                    // A pool that cannot be reached is waited for, also before a first connection.
                    let waiting = settings().pool.is_some() && pool_unreachable(&dialled, &e);
                    if by_user.load(Ordering::Relaxed) || (!connected_once && !untried && !waiting) || wants_own {
                        logs.push(format!("miner stopped: {e:#}"));
                        if let Ok(mut st) = status.lock() {
                            st.error = Some(format!("{e:#}"));
                        }
                        break;
                    }
                    // The status is that of the connection that ended: a height in it means work was received.
                    let had_work = status.lock().is_ok_and(|st| st.height.is_some());
                    let wait = reconnect_pause(&mut pause, had_work);
                    logs.push(if waiting {
                        format!("the pool at {dialled} cannot be reached: {e:#}; trying again in {} s", wait.as_secs())
                    } else {
                        format!("miner lost its node: {e:#}; reconnecting in {} s", wait.as_secs())
                    });
                    reconnecting(&status);
                    tokio::select! {
                        _ = &mut stopped => {
                            if let Ok(mut st) = status.lock() {
                                st.running = false;
                            }
                            break;
                        }
                        () = tokio::time::sleep(wait) => {}
                    }
                    continue;
                }
                pause = RECONNECT_PAUSE;
                if by_user.load(Ordering::Relaxed) {
                    break;
                }
                if restart.load(Ordering::Relaxed) {
                    if let Ok(mut st) = status.lock() {
                        st.running = true;
                    }
                    // A node that had run for long starts again as soon as the first time.
                    if local_node.is_some() && node_started.elapsed() >= RESTART_MAX {
                        restart_after = RESTART_AFTER;
                    }
                    restart_after = restart_after.saturating_mul(3).min(RESTART_MAX);
                    close_local_node(local_node.take(), &cell).await;
                    logs.push("starting the node on this computer again".into());
                    if let Some(node_settings) = &node_settings {
                        match start_local_node(node_settings.clone(), &cell).await {
                            Ok(n) => local_node = Some(n),
                            Err(e) => logs.push(format!("local node not started: {e}; mining on the remote node")),
                        }
                    }
                    node_started = Instant::now();
                    continue;
                }
                if behind.load(Ordering::Relaxed) {
                    attempt += 1;
                    logs.push(format!("{dialled} is behind the chain: moving to another node"));
                    continue;
                }
                logs.push(format!(
                    "mining paused: the processor passed {} °C or a graphics card passed {} °C",
                    limit.load(Ordering::Relaxed),
                    card_guard.limit_c
                ));
            }
            close_local_node(local_node.take(), &cell).await;
        });
        *slot = Some(Running { stop, task });
        // Remembered until the user stops it: a restart of the computer resumes it (only if the app starts with Windows).
        if let Err(e) =
            std::fs::create_dir_all(&self.dir).and_then(|()| std::fs::write(self.dir.join(RESUME_FILE), b""))
        {
            tracing::warn!("mining will not resume after a restart: {e}");
        }
        if let Ok(mut used) = self.mining_use.lock() {
            *used = science::MiningUse::of(&c.devices, threads);
        }
        self.logs.push(format!("miner started ({:?}, {threads} threads)", c.power));
        drop(slot);
        self.state()
    }

    fn is_mining(&self) -> bool {
        self.miner.lock().is_ok_and(|slot| slot.as_ref().is_some_and(|r| !r.task.is_finished()))
    }

    async fn stop_miner(&self) -> Result<Value, String> {
        let running = self.miner.lock().map_err(err)?.take();
        let _ = std::fs::remove_file(self.dir.join(RESUME_FILE));
        if let Some(r) = running {
            let _ = r.stop.send(());
            // A local node takes a moment to close its database.
            let _ = tokio::time::timeout(Duration::from_secs(45), r.task).await;
            self.logs.push("miner stopped by the user".into());
        }
        self.state()
    }

    /// Saves the settings. Keys and addresses change only through the wallet commands; the pool address is checked like every
    /// address (it must belong to this network) and an empty one means solo.
    fn save_settings(&self, mut c: AppConfig) -> Result<Value, String> {
        let old = self.config();
        // A network that cannot be opened (the mainnet before its launch values are set, an unknown name) is refused, so a bad save never
        // leaves the app unable to start its miner.
        c.network()?;
        if c.help_network {
            if c.help_port < 1_024 {
                return Err("help the network: choose a port from 1024 to 65535".into());
            }
            if !(1..=64).contains(&c.help_max_peers) {
                return Err("help the network: 1 to 64 nodes".into());
            }
            if !(10..=10_000).contains(&c.help_upload_mb) {
                return Err("help the network: 10 to 10,000 MB per hour".into());
            }
        }
        c.wallet_address = old.wallet_address;
        c.payout_address = old.payout_address;
        c.pool = match c.pool.take().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()) {
            Some(p) => {
                Address::decode(&p, c.network()?).map_err(|e| format!("pool address: {e}"))?;
                Some(p)
            }
            None => None,
        };
        if c.network != old.network {
            *self.key.lock().map_err(err)? = None;
            c.wallet_address = None;
        }
        self.save_config(c)?;
        self.state()
    }

    /// Sets the payout address of a computer that holds no wallet (pools). An empty address clears it: the miner pays the
    /// wallet again.
    fn set_payout(&self, address: &str) -> Result<Value, String> {
        let mut c = self.config();
        let address = address.trim();
        if address.is_empty() {
            c.payout_address = None;
        } else {
            Address::decode(address, c.network()?).map_err(|e| format!("payout address: {e}"))?;
            c.payout_address = Some(address.to_owned());
        }
        self.save_config(c)?;
        self.state()
    }

    /// Moves a wallet saved before the hybrid default to the hybrid address (ADR 0144, decision D4): the classical address
    /// stays in the settings so its balance stays visible, and the miner pays the hybrid address from its next start.
    fn migrate_to_hybrid(&self, secret: &[u8; 32], network: Network) -> Result<(), String> {
        let (hybrid, classical) = wallet_addresses(secret, network)?;
        let mut c = self.config();
        if c.wallet_address.as_deref() == Some(hybrid.as_str())
            && c.classical_address.as_deref() == Some(classical.as_str())
        {
            return Ok(());
        }
        c.wallet_address = Some(hybrid.clone());
        c.classical_address = Some(classical);
        self.save_config(c)?;
        self.logs.push(format!("wallet address is now the hybrid address {hybrid}; restart mining to pay it"));
        Ok(())
    }

    /// The balance, nonce and history of both accounts of the wallet (the classical one is never hidden), or of the payout
    /// address alone on a computer that holds no wallet.
    async fn overview(&self) -> Result<Value, String> {
        let c = self.config();
        let api = Api::new(&c.api);
        if let Some(primary) = c.wallet_address.clone() {
            let network = c.network()?;
            // A wallet saved before the hybrid default still holds its classical address here until the first unlock.
            let legacy = Address::decode(&primary, network).is_ok_and(|a| a.0[0] == 0);
            let classical = if legacy { None } else { c.classical_address.clone() };
            return blocking(move || {
                let account = api.account(&primary).map_err(err)?;
                let history = api.history(&primary).map_err(err)?;
                let classical = match classical {
                    Some(address) => Some(json!({
                        "address": address,
                        "account": api.account(&address).map_err(err)?,
                        "history": api.history(&address).map_err(err)?,
                    })),
                    None => None,
                };
                Ok(json!({ "account": account, "history": history, "classical": classical }))
            })
            .await;
        }
        let address = c.payout_address.ok_or("no wallet or payout address")?;
        blocking(move || {
            let account = api.account(&address).map_err(err)?;
            let history = api.history(&address).map_err(err)?;
            Ok(json!({ "account": account, "history": history, "classical": null }))
        })
        .await
    }

    fn payment_costs() -> Result<Value, String> {
        Ok(json!({
            "hybrid": wallet::payment_cost(wallet::AccountKind::Hybrid).map_err(err)?,
            "classical": wallet::payment_cost(wallet::AccountKind::Classical).map_err(err)?,
        }))
    }

    async fn send(&self, t: Transfer, broadcast: bool) -> Result<Value, String> {
        let amount: u64 = t.amount.parse().map_err(|_| "the amount is a whole number of cygnets")?;
        if amount == 0 {
            return Err("the amount must be positive".into());
        }
        if t.memo.len() > 128 {
            return Err("a memo holds at most 128 bytes".into());
        }
        self.pay(t.from, &t.to, Some(amount), t.memo.as_bytes(), broadcast).await
    }

    /// Moves everything the classical account can spend to the hybrid account: one ordinary payment of the spendable
    /// balance minus its real fee.
    async fn sweep(&self, broadcast: bool) -> Result<Value, String> {
        let network = self.config().network()?;
        let secret = self.unlocked_secret()?;
        let to = wallet::hybrid_address_of(&secret, network).map_err(err)?;
        self.pay(wallet::AccountKind::Classical, &to, None, b"", broadcast).await
    }

    /// Signs (and with `broadcast` sends) a payment from one of the wallet's two accounts. `amount` `None` pays the whole
    /// spendable balance minus the fee. The fee is the consensus minimum for the signed size, returned before anything is sent.
    async fn pay(
        &self,
        from: wallet::AccountKind,
        to: &str,
        amount: Option<u64>,
        memo: &[u8],
        broadcast: bool,
    ) -> Result<Value, String> {
        let c = self.config();
        let network = c.network()?;
        let secret = self.unlocked_secret()?;
        let key = KeyPair::from_secret(&secret);
        Address::decode(to.trim(), network).map_err(|e| format!("recipient: {e}"))?;
        let api = Api::new(&c.api);
        let (hybrid_address, classical_address) = wallet_addresses(&secret, network)?;
        let (to, memo) = (to.to_owned(), memo.to_vec());
        blocking(move || {
            let hybrid = wallet::hybrid_of(&secret);
            let sign = |nonce: u64, amount: u64, phase: wallet::ConversionPhase| match from {
                wallet::AccountKind::Hybrid => wallet::signed_transfer_hybrid(&hybrid, network, nonce, &to, amount, &memo),
                wallet::AccountKind::Classical => {
                    let signer = (phase == wallet::ConversionPhase::Hybrid).then_some(&hybrid);
                    wallet::signed_transfer_with(&key, signer, network, nonce, &to, amount, &memo)
                }
            };
            let address = if from == wallet::AccountKind::Hybrid { &hybrid_address } else { &classical_address };
            let account = api.account(address).map_err(err)?;
            // The classical account after its conversion (ADR 0134) signs with the hybrid key alone; between the two steps
            // nothing can sign. The hybrid account is never in a conversion.
            let phase = if from == wallet::AccountKind::Classical {
                quantum_phase(&api, address, &account).map_err(err)?
            } else {
                wallet::ConversionPhase::None
            };
            if phase == wallet::ConversionPhase::Created {
                return Err("the conversion to a quantum-resistant key is half done: finish it in Settings first".into());
            }
            let amount = if let Some(a) = amount {
                a
            } else {
                // The fee has a fixed width, so the size does not depend on the amount.
                let (_, _, fee) = sign(account.nonce, 1, phase).map_err(err)?;
                account
                    .spendable
                    .checked_sub(fee)
                    .filter(|a| *a > 0)
                    .ok_or("nothing to move: the spendable balance does not cover the fee")?
            };
            let (raw, id, fee) = sign(account.nonce, amount, phase).map_err(err)?;
            let total = amount.checked_add(fee).ok_or("amount too large")?;
            if total > account.spendable {
                return Err("amount and fee exceed the spendable balance".into());
            }
            if !broadcast {
                return Ok(json!({ "fee": fee.to_string(), "total": total.to_string(), "amount": amount.to_string(), "bytes": raw.len() }));
            }
            let got = api.broadcast(&raw).map_err(err)?;
            if got != hex::encode(id) {
                return Err("the node returned another transaction id".into());
            }
            Ok(json!({ "id": got, "fee": fee.to_string(), "amount": amount.to_string() }))
        })
        .await
    }

    /// Signs the link of the wallet's testnet address to a mainnet address for the testnet program (ADR 0147) and saves it as a file next
    /// to the other exports. The claim holds public data only; the recovery phrase never leaves the vault.
    fn link(&self, a: &LinkArgs) -> Result<Value, String> {
        let c = self.config();
        if c.network()? != Network::Testnet {
            return Err("the testnet program links testnet addresses; this wallet is not on the testnet".into());
        }
        let address = a
            .testnet_address
            .clone()
            .or_else(|| c.payout_address.clone())
            .or_else(|| c.wallet_address.clone())
            .ok_or("this wallet has no address yet")?;
        let secret = self.unlocked_secret()?;
        let claim = link::claim_for_address(&secret, &address, &a.mainnet_address).map_err(err)?;
        let json = serde_json::to_string_pretty(&claim).map_err(err)?;
        let name = format!("swanomaly-testnet-link-{}.json", &claim.testnet_address[claim.testnet_address.len() - 8..]);
        let path = write_new(&export_dir(&self.dir), &name, format!("{json}\n").as_bytes())?;
        self.logs.push(format!("signed the testnet link: {}", path.display()));
        Ok(json!({ "claim": claim, "path": path.display().to_string() }))
    }

    /// The conversion phase of the wallet account and the network fee of each step (ADR 0134).
    async fn quantum_status(&self) -> Result<Value, String> {
        let c = self.config();
        let network = c.network()?;
        let secret = self.unlocked_secret()?;
        let key = KeyPair::from_secret(&secret);
        let api = Api::new(&c.api);
        let from = wallet::address_of(&key, network).map_err(err)?;
        blocking(move || {
            let account = api.account(&from).map_err(err)?;
            let phase = quantum_phase(&api, &from, &account).map_err(err)?;
            let hybrid = wallet::hybrid_of(&secret);
            let fee = |step| wallet::signed_conversion(&key, &hybrid, network, 0, step).map(|(_, _, f)| f).map_err(err);
            Ok(json!({
                "phase": phase,
                "create_fee": fee(wallet::ConversionStep::Create)?.to_string(),
                "update_fee": fee(wallet::ConversionStep::Update)?.to_string(),
                "spendable": account.spendable.to_string(),
            }))
        })
        .await
    }

    /// Converts the wallet account to a hybrid key in two transactions, waiting for a block between
    /// them. Resumable: it sends only what the chain does not hold yet.
    async fn quantum_convert(&self) -> Result<Value, String> {
        let c = self.config();
        let network = c.network()?;
        let secret = self.unlocked_secret()?;
        let key = KeyPair::from_secret(&secret);
        let api = Api::new(&c.api);
        let from = wallet::address_of(&key, network).map_err(err)?;
        let logs = self.logs.clone();
        blocking(move || {
            let hybrid = wallet::hybrid_of(&secret);
            let account = api.account(&from).map_err(err)?;
            let phase = quantum_phase(&api, &from, &account).map_err(err)?;
            if phase == wallet::ConversionPhase::Hybrid {
                return Ok(json!({ "phase": phase }));
            }
            let send = |step, nonce| -> Result<u64, String> {
                let (raw, id, fee) = wallet::signed_conversion(&key, &hybrid, network, nonce, step).map_err(err)?;
                if api.broadcast(&raw).map_err(err)? != hex::encode(id) {
                    return Err("the node returned another transaction id".into());
                }
                Ok(fee)
            };
            let wait = |done: &dyn Fn(&chain::Account) -> bool| -> Result<chain::Account, String> {
                for _ in 0..200 {
                    let a = api.account(&from).map_err(err)?;
                    if done(&a) {
                        return Ok(a);
                    }
                    std::thread::sleep(Duration::from_secs(3));
                }
                Err("no block included the transaction in time; try again later".into())
            };
            let (_, _, f1) =
                wallet::signed_conversion(&key, &hybrid, network, 0, wallet::ConversionStep::Create).map_err(err)?;
            let (_, _, f2) =
                wallet::signed_conversion(&key, &hybrid, network, 0, wallet::ConversionStep::Update).map_err(err)?;
            let needed = if phase == wallet::ConversionPhase::None { f1 + f2 } else { f2 };
            if account.spendable < needed {
                return Err("not enough spendable balance for the network fees".into());
            }
            let mut current = account;
            if phase == wallet::ConversionPhase::None {
                logs.push("conversion: step 1 of 2".into());
                send(wallet::ConversionStep::Create, current.nonce)?;
                current = wait(&|a| a.multisig)?;
            }
            logs.push("conversion: step 2 of 2".into());
            let nonce = current.nonce;
            send(wallet::ConversionStep::Update, nonce)?;
            wait(&|a| a.nonce > nonce)?;
            logs.push("conversion done: the account is protected by a hybrid key".into());
            Ok(json!({ "phase": wallet::ConversionPhase::Hybrid }))
        })
        .await
    }

    fn devices(&self) -> Value {
        let c = self.config();
        let m = self.miner_status();
        let threads = c.devices.threads(c.power, cores());
        let cpu_rate = m.device_rates.iter().find(|r| r.device == "cpu").map_or(0, |r| r.attempts_per_second);
        json!({
            "device_rates": m.device_rates,
            "attempts_per_second": m.attempts_per_second,
            "cpu": {
                "name": cpu_name(),
                "cores": cores(),
                "threads": threads,
                "attempts_per_second": cpu_rate,
                "temperature_c": devices::cpu_temperature(),
                "engine": "ATM-11 v1 (built-in reference engine)",
            },
            "settings": c.devices,
            "paused_for_heat": self.heat_paused.load(Ordering::Relaxed),
            "mining": m.running,
        })
    }

    async fn earnings(&self) -> Result<Value, String> {
        let c = self.config();
        let address = c.wallet_address.clone().or(c.payout_address).ok_or("no wallet or payout address")?;
        // Rewards paid to the classical address before the wallet moved to its hybrid address stay in the earnings.
        let classical = c.classical_address.filter(|a| *a != address);
        let api = Api::new(&c.api);
        blocking(move || {
            let mut rewards = api.rewards(&address).map_err(err)?;
            let mut txs = api.history_full(&address).map_err(err)?;
            if let Some(classical) = classical {
                let older = api.rewards(&classical).map_err(err)?;
                merge_lists(&mut rewards, &older, "blocks");
                merge_lists(&mut rewards, &older, "shares");
                merge_arrays(&mut txs, &api.history_full(&classical).map_err(err)?);
            }
            let tables = api.tables().map_err(err)?;
            Ok(json!({ "address": address, "rewards": rewards, "txs": txs, "tables": tables }))
        })
        .await
    }

    /// The AI models the blocks train (the API's `/v1/ai`) and, when the API has it, the history of their closed windows. The screens show
    /// the measurement as served and never compute one.
    async fn ai(&self) -> Result<Value, String> {
        let api = Api::new(&self.config().api);
        blocking(move || {
            let ai = api.ai().map_err(err)?;
            Ok(json!({ "ai": ai, "history": api.ai_history() }))
        })
        .await
    }

    fn export(&self, f: &ExportFile) -> Result<Value, String> {
        use base64::Engine as _;
        let name = export_name(&f.name)?;
        let bytes = match (&f.text, &f.base64) {
            (Some(t), None) => t.as_bytes().to_vec(),
            (None, Some(b)) => {
                base64::engine::general_purpose::STANDARD.decode(b).map_err(|_| "the image data is not base64")?
            }
            _ => return Err("give either text or base64".into()),
        };
        if bytes.len() > 64 * 1024 * 1024 {
            return Err("the export is larger than 64 MB".into());
        }
        let path = write_new(&export_dir(&self.dir), name, &bytes)?;
        self.logs.push(format!("exported {}", path.display()));
        Ok(json!({ "path": path.display().to_string() }))
    }

    async fn health(&self) -> Value {
        let c = self.config();
        let api = Api::new(&c.api);
        let api_state = blocking(move || api.tip().map_err(err)).await;
        // While mining runs on a local node, that node is the one to check; not while the remote one stands in.
        let local = self.local_node.lock().ok().and_then(|l| l.as_ref().map(|n| n.endpoint.clone()));
        let local = local.filter(|_| !self.on_remote.load(Ordering::Relaxed));
        let node = local.unwrap_or_else(|| c.node.clone());
        // The public node has others behind it: the network is reached when one of them answers.
        let mut node_state = Err("timed out".into());
        let nodes = mainnet_nodes();
        for attempt in 0..nodes_to_try(&nodes, &node) {
            let target = node_to_dial(&nodes, &node, run_seed(), attempt);
            node_state = match tokio::time::timeout(Duration::from_secs(5), node_info(&target)).await {
                Ok(r) => r,
                Err(_) => Err("timed out".into()),
            };
            if node_state.is_ok() {
                break;
            }
        }
        json!({
            "api": match api_state { Ok(t) => json!({ "ok": true, "height": t.height }), Err(e) => json!({ "ok": false, "error": e }) },
            "node": match node_state { Ok((n, h)) => json!({ "ok": true, "network": n, "height": h }), Err(e) => json!({ "ok": false, "error": e }) },
        })
    }

    /// Runs a command; `Err` carries a message for the user.
    ///
    /// # Errors
    /// Unknown commands, bad arguments, or the command's own failure.
    #[allow(clippy::too_many_lines, reason = "one arm per command of the app")]
    pub async fn dispatch(&self, command: &str, args: Value) -> Result<Value, String> {
        match command {
            "state" => self.state(),
            "config_save" => {
                let before = self.config();
                let saved = self.save_settings(arg(args)?)?;
                // Turning "Help the network" off (or changing it) restarts a running node at once: the old one stops and takes
                // its forwarding off the router.
                if help_of(&before) != help_of(&self.config()) && self.is_mining() {
                    self.stop_miner().await?;
                    return self.start_miner();
                }
                Ok(saved)
            }
            "wallet_new_phrase" => Ok(json!({ "phrase": wallet::new_phrase().as_str() })),
            "wallet_store" => self.store_wallet(arg(args)?).await,
            "wallet_payout_only" => self.set_payout(&arg::<Payout>(args)?.address),
            "wallet_unlock" => {
                let p: Password = arg(args)?;
                let phrase = self.open_vault(p.password).await?;
                let network = self.config().network()?;
                let secret = wallet::account_secret(&phrase, network, 0).map_err(err)?;
                self.migrate_to_hybrid(&secret, network)?;
                *self.key.lock().map_err(err)? = Some(secret);
                self.state()
            }
            "wallet_lock" => {
                *self.key.lock().map_err(err)? = None;
                self.state()
            }
            "wallet_reveal" => {
                let p: Password = arg(args)?;
                Ok(json!({ "phrase": self.open_vault(p.password).await?.as_str() }))
            }
            "wallet_forget" => {
                let mut c = self.config();
                self.secrets.forget(&c.network).map_err(err)?;
                *self.key.lock().map_err(err)? = None;
                c.wallet_address = None;
                self.save_config(c)?;
                self.state()
            }
            "wallet_overview" => self.overview().await,
            "wallet_quote" => self.send(arg(args)?, false).await,
            "wallet_send" => self.send(arg(args)?, true).await,
            "wallet_sweep_quote" => self.sweep(false).await,
            "wallet_sweep" => self.sweep(true).await,
            "wallet_cost" => Self::payment_costs(),
            "wallet_link" => self.link(&arg::<LinkArgs>(args)?),
            "wallet_quantum" => self.quantum_status().await,
            "wallet_quantum_convert" => self.quantum_convert().await,
            "autostart_set" => {
                #[derive(Deserialize)]
                struct A {
                    on: bool,
                }
                autostart::set(arg::<A>(args)?.on)?;
                // Each time this is switched, mining at sign-in is off until the user ticks it.
                self.save_config(AppConfig { mine_at_sign_in: false, ..self.config() })?;
                self.state()
            }
            "miner_start" => self.start_miner(),
            "miner_stop" => self.stop_miner().await,
            "miner_status" => Ok(json!(self.miner_status())),
            "local_node_status" => Ok(json!(self.local_node_status())),
            "benchmark" => {
                let b: Bench = arg(args)?;
                let c = self.config();
                let threads = c.devices.threads(c.power, cores());
                let seconds = b.seconds.clamp(1, 60);
                self.measuring.store(true, Ordering::Relaxed);
                let attempts = blocking(move || {
                    miner_core::benchmark(1011, 1, threads, Duration::from_secs(seconds)).map_err(err)
                })
                .await;
                self.measuring.store(false, Ordering::Relaxed);
                let attempts = attempts?;
                let per_s = attempts / seconds;
                let mut c = self.config();
                c.benchmark = Some(per_s);
                self.save_config(c)?;
                Ok(json!({ "attempts_per_second": per_s, "threads": threads, "table": "ATM-11 v1" }))
            }
            "connection_health" => Ok(self.health().await),
            "devices" => {
                let mut v = self.devices();
                v["gpus"] = json!(blocking(|| Ok(devices::gpus())).await?);
                Ok(v)
            }
            "devices_save" => {
                let d: DeviceSettings = arg(args)?;
                d.check()?;
                let mut c = self.config();
                c.devices = d;
                self.save_config(c)?;
                self.temp_limit.store(d.cpu_temp_limit_c, Ordering::Relaxed);
                Ok(self.devices())
            }
            "earnings" => self.earnings().await,
            "science_state" => Ok(json!(self.science.view())),
            "science_save" => {
                self.science.save(&arg(args)?)?;
                self.logs.push(format!("scientific computing {}", if self.science.running() { "on" } else { "off" }));
                Ok(json!(self.science.view()))
            }
            "science_forget" => {
                self.science.forget()?;
                Ok(json!(self.science.view()))
            }
            "ai" => self.ai().await,
            "export_save" => self.export(&arg(args)?),
            "update_check" | "update_install" => Err("updates are checked by the installed app".into()),
            "logs" => Ok(json!({ "lines": self.logs.lines() })),
            other => Err(format!("unknown command {other}")),
        }
    }
}

/// What the screens read between two connections: the miner is still on and tries again by itself, so it offers to stop, not to start,
/// keeps the figures of the run, and shows nothing else of the connection that ended (its error is in the log).
fn reconnecting(status: &StatusCell) {
    if let Ok(mut st) = status.lock() {
        *st = st.between_connections();
    }
}

/// Completes when the CPU passes the temperature limit (checked every few seconds).
/// The temperature of each NVIDIA card, by index.
fn nvidia_temperatures() -> Vec<Option<i64>> {
    devices::gpus().into_iter().filter(|g| g.vendor == "NVIDIA").map(|g| g.temperature_c).collect()
}

/// The thermal guard of the cards that mine (a card whose driver reports no temperature is not watched).
struct CardGuard {
    cards: Vec<u32>,
    limit_c: u32,
}

impl CardGuard {
    async fn too_hot(&self, paused: bool) -> bool {
        if self.cards.is_empty() {
            return false;
        }
        let temperatures = tokio::task::spawn_blocking(nvidia_temperatures).await.unwrap_or_default();
        self.cards
            .iter()
            .any(|&i| devices::too_hot(temperatures.get(i as usize).copied().flatten(), self.limit_c, paused))
    }

    /// Ends when a card reaches its limit.
    async fn overheat(&self) {
        if self.cards.is_empty() {
            return std::future::pending().await;
        }
        loop {
            tokio::time::sleep(GUARD_EVERY).await;
            if self.too_hot(false).await {
                return;
            }
        }
    }
}

async fn overheat(limit: &AtomicU32) {
    loop {
        tokio::time::sleep(GUARD_EVERY).await;
        if devices::too_hot(devices::cpu_temperature(), limit.load(Ordering::Relaxed), false) {
            return;
        }
    }
}

async fn node_info(endpoint: &str) -> Result<(String, u64), String> {
    use swanomaly_rpc::grpc::pb;
    use swanomaly_rpc::grpc::pb::node_client::NodeClient;
    // The same channel as the miner's: an https node is checked against the system's trust store.
    let channel = swanomaly_miner::connect_channel(endpoint).await.map_err(err)?;
    let info = NodeClient::new(channel).get_network_info(pb::Empty {}).await.map_err(err)?.into_inner();
    Ok((info.network, info.height))
}

#[cfg(test)]
mod tests;
