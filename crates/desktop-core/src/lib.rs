//! Core of the miner desktop app (§17.3, ADR 0043), without any GUI: configuration, wallet and
//! vault, chain reads, miner control, logs, and [`App::dispatch`], the one entry point the Tauri
//! shell and the development bridge call with a command name and JSON arguments.

pub mod chain;
pub mod devices;
pub mod link;
pub mod update_guard;
pub mod vault;
pub mod wallet;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use swanomaly_crypto::ed25519::KeyPair;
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
}

impl Default for DeviceSettings {
    fn default() -> DeviceSettings {
        DeviceSettings {
            cpu_enabled: true,
            cpu_temp_limit_c: 90,
            gpu_enabled: false,
            gpu_power_limit_w: None,
            gpu_temp_limit_c: 83,
        }
    }
}

impl DeviceSettings {
    fn check(&self) -> Result<(), String> {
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

/// How often the thermal guard reads the CPU temperature.
const GUARD_EVERY: Duration = Duration::from_secs(5);

/// Saved settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Network: devnet, testnet, or mainnet once its launch values are set.
    pub network: String,
    /// Node gRPC endpoint.
    pub node: String,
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

/// The public testnet: where the app points on a first run of a release build, and the sources of the signed table packages.
pub const TESTNET_NODE: &str = "https://node-us-central.swanomaly.org";
/// The public API of the public testnet.
pub const TESTNET_API: &str = "https://api.swanomaly.org";
/// Where the public testnet serves its signed table packages.
pub const TESTNET_PACKAGES: &str = "https://swanomaly.org/packages";
/// The public key (hex) the testnet packages are signed with. A public key, not a secret.
pub const TESTNET_RELEASE_KEY: &str = "26d5646af248c59231e3d1645289897bd78a7d75862bdbc88855bcb02fd84bf1";

/// The public mainnet's node endpoint, filled in at launch (an internal working paper); `None` until the founder has set it.
pub const MAINNET_NODE: Option<&str> = None;
/// The public API of the public mainnet; `None` until set.
pub const MAINNET_API: Option<&str> = None;
/// Where the public mainnet serves its signed table packages; `None` until set.
pub const MAINNET_PACKAGES: Option<&str> = None;
/// The public key (hex) the mainnet packages are signed with: the public half of the founder's mainnet release key, made on his computer on 2026-12-16
/// (`tools/make-release-key.sh`). A public value, not a secret.
pub const MAINNET_RELEASE_KEY: Option<&str> = Some("c06f18ddc0f45b32e35ff9bacc81de19f5144153ca6c3c4b94aa4bfda3848cb2");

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

struct Running {
    stop: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

/// The app state behind the commands.
pub struct App {
    dir: PathBuf,
    secrets: SecretStore,
    config: Mutex<AppConfig>,
    key: Mutex<Option<zeroize::Zeroizing<[u8; 32]>>>,
    status: StatusCell,
    miner: Mutex<Option<Running>>,
    logs: LogBuffer,
    heat_paused: Arc<AtomicBool>,
    temp_limit: Arc<AtomicU32>,
}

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

    /// Like [`App::new`], with the settings a first run starts from (a release build passes [`AppConfig::public_testnet`]).
    #[must_use]
    pub fn with_default(dir: PathBuf, secrets: SecretStore, logs: LogBuffer, first_run: AppConfig) -> App {
        let config: AppConfig = std::fs::read_to_string(dir.join("config.json"))
            .ok()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or(first_run);
        let limit = config.devices.cpu_temp_limit_c;
        App {
            dir,
            secrets,
            config: Mutex::new(config),
            key: Mutex::new(None),
            status: Arc::new(Mutex::new(MinerStatus::default())),
            miner: Mutex::new(None),
            logs,
            heat_paused: Arc::new(AtomicBool::new(false)),
            temp_limit: Arc::new(AtomicU32::new(limit)),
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

    fn state(&self) -> Result<Value, String> {
        let c = self.config();
        let has_vault = self.secrets.load(&c.network).map_err(err)?.is_some();
        let unlocked = self.key.lock().map_err(err)?.is_some();
        Ok(json!({
            "config": c,
            "wallet": {
                "exists": has_vault,
                "unlocked": unlocked,
                "address": c.wallet_address,
                "classical_address": c.classical_address,
                "payout_only": c.payout_address,
            },
            "miner": self.miner_status(),
            "cores": cores(),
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

    fn start_miner(&self) -> Result<Value, String> {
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
        let cfg = c.clone();
        let settings = move || Settings {
            endpoint: cfg.node.clone(),
            payout: payout.clone(),
            threads: cfg.power.threads(cores()),
            batch: 8,
            blocks: None,
            cache: swanomaly_miner::default_cache(),
            // On the testnet and the mainnet the engines come from the signed packages (the built-in ones cover few tables).
            sources: match network {
                Network::Testnet => vec![TESTNET_PACKAGES.to_string()],
                Network::Mainnet => MAINNET_PACKAGES.map(str::to_owned).into_iter().collect(),
                Network::Devnet => Vec::new(),
            },
            local_packages: Vec::new(),
            release_key: match network {
                Network::Testnet => key_from_hex(TESTNET_RELEASE_KEY),
                Network::Mainnet => MAINNET_RELEASE_KEY.and_then(key_from_hex),
                Network::Devnet => None,
            },
            builtin: true,
            gpu: cfg.devices.gpu_enabled.then_some(0),
            gpu_only: cfg.devices.gpu_enabled && !cfg.devices.cpu_enabled,
            pool: cfg.pool.clone(),
        };
        let (stop, stopped) = oneshot::channel::<()>();
        let status = Arc::clone(&self.status);
        let logs = self.logs.clone();
        let heat = Arc::clone(&self.heat_paused);
        let limit = Arc::clone(&self.temp_limit);
        let task = tokio::spawn(async move {
            let mut stopped = stopped;
            let mut pause = 2u64;
            let mut connected_once = false;
            loop {
                // Thermal guard (§17.3 Devices): wait until the CPU is 5 °C under its limit.
                while devices::too_hot(devices::cpu_temperature(), limit.load(Ordering::Relaxed), true) {
                    heat.store(true, Ordering::Relaxed);
                    tokio::select! {
                        _ = &mut stopped => {
                            heat.store(false, Ordering::Relaxed);
                            return;
                        }
                        () = tokio::time::sleep(GUARD_EVERY) => {}
                    }
                }
                heat.store(false, Ordering::Relaxed);
                let by_user = AtomicBool::new(false);
                let shutdown = async {
                    tokio::select! {
                        _ = &mut stopped => by_user.store(true, Ordering::Relaxed),
                        () = overheat(&limit) => {}
                    }
                };
                if let Err(e) = swanomaly_miner::mine(settings(), shutdown, Arc::clone(&status)).await {
                    // Losing a node that was connected (restart, network drop) is retried with a growing pause
                    // (2 s up to 30 s); a failure before the first connection stops the miner with its error.
                    connected_once |= status.lock().is_ok_and(|st| st.network.is_some());
                    if by_user.load(Ordering::Relaxed) || !connected_once {
                        logs.push(format!("miner stopped: {e:#}"));
                        return;
                    }
                    logs.push(format!("miner lost its node: {e:#}; reconnecting in {pause} s"));
                    tokio::select! {
                        _ = &mut stopped => return,
                        () = tokio::time::sleep(std::time::Duration::from_secs(pause)) => {}
                    }
                    pause = (pause * 2).min(30);
                    continue;
                }
                pause = 2;
                if by_user.load(Ordering::Relaxed) {
                    return;
                }
                logs.push(format!("mining paused: the processor passed {} °C", limit.load(Ordering::Relaxed)));
            }
        });
        *slot = Some(Running { stop, task });
        self.logs.push(format!("miner started ({:?}, {} threads)", c.power, c.power.threads(cores())));
        drop(slot);
        self.state()
    }

    async fn stop_miner(&self) -> Result<Value, String> {
        let running = self.miner.lock().map_err(err)?.take();
        if let Some(r) = running {
            let _ = r.stop.send(());
            let _ = tokio::time::timeout(Duration::from_secs(10), r.task).await;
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
        let threads = c.power.threads(cores());
        json!({
            "cpu": {
                "name": cpu_name(),
                "cores": cores(),
                "threads": threads,
                "attempts_per_second": m.attempts_per_second,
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
        let node = c.node.clone();
        let node_state = match tokio::time::timeout(Duration::from_secs(5), node_info(&node)).await {
            Ok(r) => r,
            Err(_) => Err("timed out".into()),
        };
        json!({
            "api": match api_state { Ok(t) => json!({ "ok": true, "height": t.height }), Err(e) => json!({ "ok": false, "error": e }) },
            "node": match node_state { Ok((n, h)) => json!({ "ok": true, "network": n, "height": h }), Err(e) => json!({ "ok": false, "error": e }) },
        })
    }

    /// Runs a command; `Err` carries a message for the user.
    ///
    /// # Errors
    /// Unknown commands, bad arguments, or the command's own failure.
    pub async fn dispatch(&self, command: &str, args: Value) -> Result<Value, String> {
        match command {
            "state" => self.state(),
            "config_save" => self.save_settings(arg(args)?),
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
            "miner_start" => self.start_miner(),
            "miner_stop" => self.stop_miner().await,
            "miner_status" => Ok(json!(self.miner_status())),
            "benchmark" => {
                let b: Bench = arg(args)?;
                let threads = self.config().power.threads(cores());
                let seconds = b.seconds.clamp(1, 60);
                let attempts = blocking(move || {
                    miner_core::benchmark(1011, 1, threads, Duration::from_secs(seconds)).map_err(err)
                })
                .await?;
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
            "ai" => self.ai().await,
            "export_save" => self.export(&arg(args)?),
            "update_check" | "update_install" => Err("updates are checked by the installed app".into()),
            "logs" => Ok(json!({ "lines": self.logs.lines() })),
            other => Err(format!("unknown command {other}")),
        }
    }
}

/// Completes when the CPU passes the temperature limit (checked every few seconds).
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
