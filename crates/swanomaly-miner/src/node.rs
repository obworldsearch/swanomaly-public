//! The miner's own full node ("local node" mode): the `swanomaly-node` program run as a child process.
//!
//! The node is not linked into the miner. It stays the same program that operators run, a fault in it does not take the miner or
//! the wallet down (release builds abort on panic), and the miner does not need the node's storage and network libraries to build.
//! The link between the two is small:
//!
//! - the child is started with `run --supervised`: it writes one `sync …` line when its sync figures change, logs to a file, and
//!   stops cleanly when its standard input closes, which also happens if the miner dies, so no node is left behind;
//! - the miner takes work from the child's gRPC port on the loopback, exactly as from a remote node, and only while the child
//!   says it is in step with its peers.
//!
//! What a network needs is read from one directory: `genesis.json`, `genesis.hash` (optional, the published hash), `peers.txt`
//! (one peer address per line) and `real-data/<table id>.rds` when the genesis trains on real data.

use std::io::{BufRead as _, BufReader};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, ensure};
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_client::NodeClient;
use tokio::sync::watch;

use crate::launch::{LAG_CHECK_EVERY, left_behind};
use crate::{Settings, StatusCell, TemplateRefused, connect_channel, mine};

/// Start of a status line of a supervised node.
const STATUS_PREFIX: &str = "sync ";
/// Start of the line that says where a request to be reachable stands.
const REACH_PREFIX: &str = "reach state=";
/// The node must stay in step this long before the miner starts.
const SETTLE: Duration = Duration::from_secs(3);
/// Out of step this long, the miner pauses (a block that is still being fetched is not worth a pause).
const GRACE: Duration = Duration::from_secs(20);
/// Behind by more than this many blocks, the miner pauses at once.
const FAR_BEHIND: u64 = 3;
/// A node that does not stop by itself in this time is killed (its database survives that).
const STOP_WAIT: Duration = Duration::from_secs(30);
/// How long a start waits for another process to release the node's database.
const LOCK_WAIT: Duration = Duration::from_secs(15);
/// Pause before mining again after the miner lost its own node's gRPC link.
const RETRY: Duration = Duration::from_secs(5);
/// Longest pause between two tries of a node that does not answer.
const MAX_PAUSE: Duration = Duration::from_secs(30);
/// How often the own node's height is compared with a remote node's while it is mined on.
const OWN_CHECK_EVERY: Duration = if cfg!(test) { Duration::from_millis(200) } else { LAG_CHECK_EVERY };
/// How long an own node found behind the remote ones is left alone, although it says it is in step.
const DISTRUST: Duration = if cfg!(test) { Duration::from_secs(4) } else { Duration::from_secs(600) };

/// Where a local node stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeState {
    /// Started, nothing reported yet.
    #[default]
    Starting,
    /// No peer is connected.
    NoPeers,
    /// Downloading and checking blocks.
    Syncing,
    /// In step with its peers.
    Synced,
    /// The process has ended.
    Stopped,
}

/// The latest figures of a local node.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct NodeStatus {
    /// State.
    pub state: NodeState,
    /// Height of the node's tip.
    pub height: u64,
    /// Highest height its peers announced.
    pub best_height: u64,
    /// Connected peers.
    pub peers: u64,
}

impl NodeStatus {
    /// Reads a status line of the node; `None` for any other text.
    #[must_use]
    pub fn parse(line: &str) -> Option<NodeStatus> {
        let mut out = NodeStatus::default();
        let mut fields = 0;
        for part in line.strip_prefix(STATUS_PREFIX)?.split_whitespace() {
            let (name, value) = part.split_once('=')?;
            match name {
                "state" => {
                    out.state = match value {
                        "no_peers" => NodeState::NoPeers,
                        "syncing" => NodeState::Syncing,
                        "synced" => NodeState::Synced,
                        _ => return None,
                    }
                }
                "height" => out.height = value.parse().ok()?,
                "best" => out.best_height = value.parse().ok()?,
                "peers" => out.peers = value.parse().ok()?,
                _ => continue,
            }
            fields += 1;
        }
        (fields == 4).then_some(out)
    }

    fn far_behind(self) -> bool {
        self.state == NodeState::Syncing && self.best_height > self.height.saturating_add(FAR_BEHIND)
    }
}

/// How a local node is started.
#[derive(Debug, Clone)]
pub struct NodeSettings {
    /// The `swanomaly-node` program.
    pub binary: PathBuf,
    /// Directory with `genesis.json`, `peers.txt`, `genesis.hash` and `real-data/`.
    pub network_dir: PathBuf,
    /// Directory under which each genesis gets its own data directory.
    pub data_dir: PathBuf,
    /// Peers added to those of `peers.txt`.
    pub peers: Vec<String>,
    /// Peer-to-peer listen address; `None` only connects out, unless no peer is known.
    pub listen: Option<String>,
    /// Keep only the recent block bodies.
    pub prune: bool,
    /// Fast sync from a peer's snapshot at this trusted block, `height:hash`.
    pub fast_sync: Option<String>,
    /// The published genesis hash (hex); overrides `genesis.hash`.
    pub genesis_hash: Option<String>,
    /// Let other nodes connect to this one. `None` unless the user asked for it: nothing is asked of any router.
    pub help: Option<HelpSettings>,
}

/// A node that others may connect to, on one port of this computer (TCP and UDP): the peer-to-peer port and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpSettings {
    /// Ask the home router (`UPnP`) to forward the port; otherwise the user forwards it by hand.
    pub upnp: bool,
    /// The port.
    pub port: u16,
    /// Nodes accepted from outside at once.
    pub max_peers: u32,
    /// Ceiling on what is served to them in sync answers, MB per hour.
    pub upload_mb_per_hour: u32,
}

/// The address of this computer on its home network: the one a packet to the internet leaves from (nothing is sent).
#[must_use]
pub fn lan_address() -> Ipv4Addr {
    let from = || {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        // Connecting a datagram socket only picks the route; 198.51.100.1 is a documentation address.
        socket.connect("198.51.100.1:9").ok()?;
        match socket.local_addr().ok()?.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        }
    };
    from().unwrap_or(Ipv4Addr::UNSPECIFIED)
}

/// The arguments that make the node reachable, or `None` when the port is taken (another node, another program): the node then
/// runs as an ordinary one rather than not at all.
fn help_arguments(help: HelpSettings, address: Ipv4Addr) -> Option<Vec<std::ffi::OsString>> {
    let at = SocketAddr::from((address, help.port));
    if TcpListener::bind(at).is_err() || UdpSocket::bind(at).is_err() {
        tracing::warn!(port = help.port, "that port is taken on this computer: the node does not accept connections");
        return None;
    }
    let port = help.port;
    let mut args: Vec<std::ffi::OsString> = vec![
        "--p2p".into(),
        format!("/ip4/{address}/tcp/{port}").into(),
        "--p2p".into(),
        format!("/ip4/{address}/udp/{port}/quic-v1").into(),
        "--max-inbound".into(),
        help.max_peers.to_string().into(),
        "--serve-limit-mb-per-hour".into(),
        help.upload_mb_per_hour.to_string().into(),
    ];
    if help.upnp {
        args.push("--upnp".into());
    } else {
        args.extend(["--announce-port".into(), port.to_string().into()]);
    }
    Some(args)
}

/// A directory or program next to the running program.
#[must_use]
pub fn beside_program(name: &str) -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name))).unwrap_or_else(|| PathBuf::from(name))
}

/// Where the genesis, the peers and the data files are when nothing else is said: `network` beside the program, or, for a
/// Linux package (the program is in `/usr/bin`), `share/swanomaly/network` next to it.
#[must_use]
pub fn default_network_dir() -> PathBuf {
    let beside = beside_program("network");
    let packaged = beside_program("../share/swanomaly/network");
    if !beside.is_dir() && packaged.is_dir() { packaged } else { beside }
}

/// The engine packages shipped with a download, `packages/*.aurpkg` in the network directory. They are only a source: the miner
/// checks each one against the hash recorded on the chain and the release key, exactly like a downloaded one.
#[must_use]
pub fn bundled_packages(network_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(network_dir.join("packages")) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "aurpkg"))
        .collect();
    out.sort();
    out
}

/// Whether the shipped network is a test one: `tools/test-network.sh` puts a `TEST-NETWORK` file in its directory.
#[must_use]
pub fn is_test_network(network_dir: &Path) -> bool {
    network_dir.join("TEST-NETWORK").is_file()
}

/// The node program shipped next to the miner.
#[must_use]
pub fn default_binary() -> PathBuf {
    beside_program(if cfg!(windows) { "swanomaly-node.exe" } else { "swanomaly-node" })
}

/// The node data directory in the platform's data directory.
#[must_use]
pub fn default_data_dir() -> PathBuf {
    crate::default_cache().with_file_name("node")
}

/// The peers of a `peers.txt`: one address per line, `#` starts a comment.
fn peers_of(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().map(|l| l.split('#').next().unwrap_or_default().trim()).filter(|l| !l.is_empty()).map(str::to_owned)
}

/// The arguments of `run` for these settings.
fn run_arguments(s: &NodeSettings, data: &Path, grpc: SocketAddr) -> anyhow::Result<Vec<std::ffi::OsString>> {
    let mut args: Vec<std::ffi::OsString> = vec![
        "run".into(),
        "--supervised".into(),
        "--data-dir".into(),
        data.into(),
        "--grpc".into(),
        grpc.to_string().into(),
    ];
    let real_data = s.network_dir.join("real-data");
    if real_data.is_dir() {
        args.extend(["--real-data-dir".into(), real_data.into_os_string()]);
    }
    let mut peers = match std::fs::read_to_string(s.network_dir.join("peers.txt")) {
        Ok(text) => peers_of(&text).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e).context("reading peers.txt"),
    };
    peers.extend(s.peers.iter().cloned());
    for p in &peers {
        args.extend(["--bootnode".into(), p.into()]);
    }
    // The signed list of entry points, when the network's folder holds one: the node checks its signature itself.
    let entry_list = s.network_dir.join("fallback-peers.txt");
    if entry_list.is_file() {
        args.extend(["--entry-list".into(), entry_list.into_os_string()]);
    }
    // With no known peer the node must listen: that is also what makes it ask the network's DNS seeds.
    if let Some(help) = s.help.and_then(|h| help_arguments(h, lan_address())) {
        args.extend(help);
    } else if let Some(listen) = s.listen.clone().or_else(|| peers.is_empty().then(|| "/ip4/0.0.0.0/tcp/0".to_owned()))
    {
        args.extend(["--p2p".into(), listen.into()]);
    }
    if s.prune {
        args.push("--prune".into());
    }
    if let Some(checkpoint) = &s.fast_sync {
        args.extend(["--fast-sync".into(), checkpoint.into()]);
    }
    Ok(args)
}

fn command(binary: &Path) -> Command {
    let mut c = Command::new(binary);
    // Its own process group: a Ctrl-C in the terminal reaches the miner, which then stops the node in order.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    // No console window next to the desktop app.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c
}

/// The last lines of the node's log, for an error message.
fn tail(log: &Path) -> String {
    let text = std::fs::read(log).map_or_default(|b| String::from_utf8_lossy(&b).into_owned());
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(8)..].join("\n")
}

/// A running local node. Dropping it stops the process.
pub struct LocalNode {
    child: Child,
    stdin: Option<ChildStdin>,
    status: watch::Receiver<NodeStatus>,
    /// The last word of the node on being reachable; empty while it has said nothing.
    reach: watch::Receiver<String>,
    endpoint: String,
    genesis_hash: String,
    log: PathBuf,
}

impl LocalNode {
    /// Initialises the data directory from the genesis (checked against it when it exists) and starts the node. Blocking.
    ///
    /// # Errors
    /// A missing program or genesis, a genesis other than the published one, or a node that does not start.
    pub fn start(s: &NodeSettings) -> anyhow::Result<LocalNode> {
        ensure!(s.binary.is_file(), "the node program {} is not there (--node-bin)", s.binary.display());
        let genesis = s.network_dir.join("genesis.json");
        let bytes =
            std::fs::read(&genesis).with_context(|| format!("reading {} (--network-dir)", genesis.display()))?;
        // One data directory per genesis file, so a new test network does not meet the old database.
        let data = s.data_dir.join(&hex::encode(blake3::hash(&bytes).as_bytes())[..16]);
        std::fs::create_dir_all(&data).with_context(|| format!("creating {}", data.display()))?;

        // The node of a miner that has just been killed or stopped needs a moment to release its database: wait for it.
        let asked = Instant::now();
        let init = loop {
            let init = command(&s.binary)
                .args(["init", "--data-dir"])
                .arg(&data)
                .arg("--genesis")
                .arg(&genesis)
                .stdin(Stdio::null())
                .output()
                .context("starting the node program")?;
            let locked = !init.status.success() && String::from_utf8_lossy(&init.stderr).contains("LOCK");
            if !locked || asked.elapsed() >= LOCK_WAIT {
                break init;
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        let printed = String::from_utf8_lossy(&init.stdout);
        ensure!(
            init.status.success(),
            "the node did not open {} (is another node using it?): {}",
            data.display(),
            String::from_utf8_lossy(&init.stderr).trim()
        );
        let genesis_hash = printed
            .lines()
            .find_map(|l| l.rsplit_once("at genesis ").map(|(_, h)| h.trim().to_owned()))
            .context("the node did not print the genesis hash")?;
        let published = match &s.genesis_hash {
            Some(h) => Some(h.clone()),
            None => std::fs::read_to_string(s.network_dir.join("genesis.hash")).ok(),
        };
        if let Some(published) = published {
            ensure!(
                published.trim().eq_ignore_ascii_case(&genesis_hash),
                "the genesis file has hash {genesis_hash}, not the published {}: do not use it",
                published.trim()
            );
        }

        // A free loopback port for the miner's link.
        let grpc = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
        let args = run_arguments(s, &data, grpc)?;
        let log = data.join("node.log");
        // The log of the previous run is kept, one file back.
        if log.exists() {
            let _ = std::fs::rename(&log, data.join("node.log.1"));
        }
        let mut child = command(&s.binary)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&log).with_context(|| format!("creating {}", log.display()))?)
            .spawn()
            .context("starting the node program")?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().context("no output of the node")?;
        let (tx, status) = watch::channel(NodeStatus::default());
        let (reach_tx, reach) = watch::channel(String::new());
        std::thread::Builder::new().name("swanomaly-node-status".into()).spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(new) = NodeStatus::parse(&line) {
                    tx.send_if_modified(|old| std::mem::replace(old, new) != new);
                } else if let Some(word) = line.strip_prefix(REACH_PREFIX) {
                    let _ = reach_tx.send(word.trim().to_owned());
                }
            }
            tx.send_modify(|s| s.state = NodeState::Stopped);
        })?;
        tracing::info!(genesis = %genesis_hash, data = %data.display(), log = %log.display(), "local node started");
        Ok(LocalNode { child, stdin, status, reach, endpoint: format!("http://{grpc}"), genesis_hash, log })
    }

    /// The gRPC endpoint of the node, on the loopback.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Follows the node's sync figures.
    #[must_use]
    pub fn status(&self) -> watch::Receiver<NodeStatus> {
        self.status.clone()
    }

    /// Follows where the request to be reachable stands.
    #[must_use]
    pub fn reach(&self) -> watch::Receiver<String> {
        self.reach.clone()
    }

    /// The node as [`mine_with_fallback`] follows it.
    #[must_use]
    pub fn own(&self) -> OwnNode {
        OwnNode { figures: self.status(), endpoint: self.endpoint.clone(), genesis_hash: self.genesis_hash.clone() }
    }

    fn stopped_error(&self) -> anyhow::Error {
        anyhow::anyhow!("the local node stopped; end of {}:\n{}", self.log.display(), tail(&self.log))
    }

    /// Checks that what answers on the port is the node that was started.
    async fn check_endpoint(&self) -> anyhow::Result<()> {
        let channel = connect_channel(&self.endpoint).await.context("connecting to the local node")?;
        let info = NodeClient::new(channel).get_network_info(pb::Empty {}).await?.into_inner();
        ensure!(
            hex::encode(&info.genesis_hash) == self.genesis_hash,
            "another node answers on {}: not mining on it",
            self.endpoint
        );
        Ok(())
    }

    /// Waits until the node has been in step with its peers for a few seconds, reporting progress to the log.
    async fn wait_synced(&self, status: &mut watch::Receiver<NodeStatus>) -> anyhow::Result<()> {
        let mut since = None;
        let mut logged = Instant::now();
        loop {
            let now = *status.borrow_and_update();
            match now.state {
                NodeState::Stopped => return Err(self.stopped_error()),
                NodeState::Synced => {
                    if since.get_or_insert_with(Instant::now).elapsed() >= SETTLE {
                        return Ok(());
                    }
                }
                _ => since = None,
            }
            if logged.elapsed() >= Duration::from_secs(10) {
                logged = Instant::now();
                if now.state == NodeState::NoPeers {
                    tracing::warn!(
                        height = now.height,
                        "the local node has no peer yet: not mining (peers.txt or --peer)"
                    );
                } else {
                    tracing::info!(
                        height = now.height,
                        best = now.best_height,
                        peers = now.peers,
                        "local node syncing"
                    );
                }
            }
            tokio::select! {
                _ = status.changed() => {}
                () = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
    }

    /// Closes the node's standard input and waits for it to end; kills it after [`STOP_WAIT`]. Blocking; safe to call twice.
    pub fn stop(&mut self) {
        if self.stdin.take().is_none() {
            return;
        }
        let asked = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    tracing::info!(%status, "local node stopped");
                    return;
                }
                Ok(None) if asked.elapsed() < STOP_WAIT => std::thread::sleep(Duration::from_millis(100)),
                _ => break,
            }
        }
        tracing::warn!("the local node did not stop in time: ending its process");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for LocalNode {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The miner's own node as the mining loop follows it: its figures, its endpoint and its genesis.
#[derive(Debug, Clone)]
pub struct OwnNode {
    /// Sync figures of the node.
    pub figures: watch::Receiver<NodeStatus>,
    /// Its gRPC endpoint, on the loopback.
    pub endpoint: String,
    /// The genesis hash (hex) it was started on.
    pub genesis_hash: String,
}

/// The nodes elsewhere, mined on while the own node cannot mine.
#[derive(Debug, Clone)]
pub struct Remote {
    /// gRPC endpoints, in the order they are tried; the next one is taken when one is lost. Never empty.
    pub endpoints: Vec<String>,
    /// The genesis hash (hex) it must report when there is no own node to compare with.
    pub genesis_hash: Option<String>,
}

/// Mines on the own node whenever it is in step with its peers, and on a `remote` node while it is catching up, out of step,
/// behind the remote nodes although its own peers say otherwise (it is then left alone for ten minutes),
/// stopped or was never started (`own` is `None`). `on_remote` says which of the two is in use. A remote node must report the
/// genesis of the own node (or `remote.genesis_hash` without one): a node of another chain is never mined on.
///
/// # Errors
/// A template that pays another address, settings that are refused, or remote nodes that never answered when there is no own
/// node to wait for.
pub async fn mine_with_fallback(
    own: Option<OwnNode>,
    remote: Remote,
    settings: impl Fn() -> anyhow::Result<Settings>,
    shutdown: impl std::future::Future<Output = ()>,
    status: StatusCell,
    on_remote: Arc<AtomicBool>,
) -> anyhow::Result<()> {
    let result = choose_and_mine(own, &remote, &settings, shutdown, &status, &on_remote).await;
    on_remote.store(false, Ordering::Relaxed);
    if let Ok(mut st) = status.lock() {
        st.running = false;
        st.attempts_per_second = 0;
    }
    result
}

/// Whether the own node can be mined on now: it says it is in step.
fn in_step(own: Option<&OwnNode>) -> bool {
    own.is_some_and(|o| o.figures.borrow().state == NodeState::Synced)
}

/// Completes once the own node has been in step for [`SETTLE`]; never without an own node or after it has ended.
async fn settled(own: Option<&OwnNode>) {
    let Some(own) = own else { return std::future::pending().await };
    let mut figures = own.figures.clone();
    let mut since = None;
    loop {
        let state = figures.borrow_and_update().state;
        match state {
            NodeState::Synced => {
                if since.get_or_insert_with(Instant::now).elapsed() >= SETTLE {
                    return;
                }
            }
            NodeState::Stopped => return std::future::pending().await,
            _ => since = None,
        }
        tokio::select! {
            changed = figures.changed() => if changed.is_err() { return std::future::pending().await },
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
    }
}

/// [`settled`], not before `after` when the own node was found behind.
async fn back_in_step(own: Option<&OwnNode>, after: Option<Instant>) {
    if let Some(after) = after {
        tokio::time::sleep(after.saturating_duration_since(Instant::now())).await;
    }
    settled(own).await;
}

/// Checks that the node at `endpoint` answers and, when a genesis is expected, that it is on that chain.
async fn check_chain(endpoint: &str, expected: Option<&str>) -> anyhow::Result<()> {
    let channel = connect_channel(endpoint).await.with_context(|| format!("connecting to {endpoint}"))?;
    let info = NodeClient::new(channel).get_network_info(pb::Empty {}).await?.into_inner();
    if let Some(expected) = expected {
        ensure!(
            hex::encode(&info.genesis_hash).eq_ignore_ascii_case(expected),
            "the node at {endpoint} is on another chain: not mining on it"
        );
    }
    Ok(())
}

#[allow(clippy::too_many_lines, reason = "one loop: which node, then why it was left")]
async fn choose_and_mine(
    own: Option<OwnNode>,
    remote: &Remote,
    settings: &impl Fn() -> anyhow::Result<Settings>,
    shutdown: impl std::future::Future<Output = ()>,
    status: &StatusCell,
    on_remote: &AtomicBool,
) -> anyhow::Result<()> {
    ensure!(!remote.endpoints.is_empty(), "no remote node to mine on");
    tokio::pin!(shutdown);
    let own = own.as_ref();
    let expected = own.map(|o| o.genesis_hash.clone()).or_else(|| remote.genesis_hash.clone());
    // Whether a node has handed out work: before that, an error of the settings or of the only node ends mining.
    let mut connected = false;
    let mut pause = RETRY;
    // Which remote node is tried, and how many failed in a row.
    let mut attempt = 0;
    let mut failed = 0;
    // Set while the own node is not believed: until then, mining stays on a remote node.
    let mut distrusted: Option<Instant> = None;
    loop {
        waiting(status);
        let trusted = distrusted.is_none_or(|until| Instant::now() >= until);
        // A node that has just come into step is given the time to stay so before it is chosen.
        if trusted && in_step(own) {
            tokio::select! {
                () = settled(own) => {}
                () = &mut shutdown => return Ok(()),
                () = tokio::time::sleep(SETTLE + Duration::from_secs(2)) => {}
            }
        }
        let local = own.filter(|_| trusted && in_step(own));
        let endpoint =
            local.map_or_else(|| remote.endpoints[attempt % remote.endpoints.len()].clone(), |o| o.endpoint.clone());
        let checked = tokio::select! {
            r = check_chain(&endpoint, expected.as_deref()) => r,
            () = &mut shutdown => return Ok(()),
        };
        // The remote node stands in only once it has been checked: until then mining waits for the own node.
        on_remote.store(local.is_none() && checked.is_ok(), Ordering::Relaxed);
        if let Err(e) = checked {
            tracing::warn!(error = %format!("{e:#}"), "that node cannot be mined on");
            if local.is_none() {
                attempt += 1;
                failed += 1;
                // Another one has not been tried yet: take it at once.
                if failed < remote.endpoints.len() {
                    continue;
                }
                if own.is_none() && !connected {
                    return Err(e);
                }
                failed = 0;
            }
            tokio::select! {
                () = &mut shutdown => return Ok(()),
                () = back_in_step(own, distrusted), if local.is_none() => {}
                () = tokio::time::sleep(pause) => {}
            }
            pause = (pause * 2).min(MAX_PAUSE);
            continue;
        }
        failed = 0;
        let mut s = settings()?;
        s.endpoint = endpoint;
        if let Some(o) = local {
            tracing::info!(height = o.figures.borrow().height, "the local node is in step: mining on it");
        } else {
            tracing::info!(node = %s.endpoint, "mining on a remote node");
        }
        let asked = Arc::new(AtomicBool::new(false));
        let switched = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));
        // A remote node that stopped following the chain is left for another one.
        let others: Vec<&str> = remote.endpoints.iter().map(String::as_str).collect();
        let current = s.endpoint.clone();
        // The own node is compared with the remote ones too: its peers may be as far behind as itself.
        let compared: Vec<&str> = match local {
            Some(o) => std::iter::once(o.endpoint.as_str()).chain(others).collect(),
            None => others,
        };
        let every = if local.is_some() { OWN_CHECK_EVERY } else { LAG_CHECK_EVERY };
        let stop = {
            let (asked, switched, behind) = (Arc::clone(&asked), Arc::clone(&switched), Arc::clone(&behind));
            let shutdown = &mut shutdown;
            let (compared, current) = (&compared, &current);
            async move {
                let other = async {
                    match local {
                        Some(o) => out_of_step(o.figures.clone()).await,
                        None => back_in_step(own, distrusted).await,
                    }
                };
                tokio::select! {
                    () = shutdown => asked.store(true, Ordering::Relaxed),
                    () = other => switched.store(true, Ordering::Relaxed),
                    () = left_behind(compared, current, every) => behind.store(true, Ordering::Relaxed),
                }
            }
        };
        let mined = Box::pin(mine(s, stop, Arc::clone(status))).await;
        connected |= status.lock().is_ok_and(|st| st.network.is_some());
        // A shutdown that has completed must not be awaited again.
        if asked.load(Ordering::Relaxed) {
            return mined;
        }
        match mined {
            Ok(()) if behind.load(Ordering::Relaxed) => {
                tracing::warn!(node = %current, "that node is behind the chain: moving to another one");
                if local.is_some() {
                    distrusted = Some(Instant::now() + DISTRUST);
                } else {
                    attempt += 1;
                }
            }
            // Blocks asked for are published.
            Ok(()) if !switched.load(Ordering::Relaxed) => return Ok(()),
            Ok(()) => pause = RETRY,
            Err(e) if e.downcast_ref::<TemplateRefused>().is_some() => return Err(e),
            // A wrong payout address or setting shows at once; with no other node to wait for, do not retry it for ever.
            Err(e) if !connected && (own.is_none() || local.is_some()) => return Err(e),
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "miner stopped; starting again");
                if local.is_none() {
                    attempt += 1;
                }
                if let Ok(mut st) = status.lock() {
                    st.error = None;
                }
                tokio::select! {
                    () = &mut shutdown => return Ok(()),
                    () = back_in_step(own, distrusted), if local.is_none() => {}
                    () = tokio::time::sleep(pause) => {}
                }
                pause = (pause * 2).min(MAX_PAUSE);
            }
        }
    }
}

/// Completes when the node has ended, is far behind, or has been out of step for [`GRACE`].
async fn out_of_step(mut status: watch::Receiver<NodeStatus>) {
    let mut since: Option<Instant> = None;
    loop {
        let now = *status.borrow_and_update();
        if now.state == NodeState::Stopped || now.far_behind() {
            return;
        }
        if now.state == NodeState::Synced {
            since = None;
        } else if since.get_or_insert_with(Instant::now).elapsed() >= GRACE {
            return;
        }
        tokio::select! {
            changed = status.changed() => if changed.is_err() { return },
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
    }
}

/// Marks the miner as on, though it may only be waiting for its node: the screens then offer to stop it.
fn waiting(status: &StatusCell) {
    if let Ok(mut st) = status.lock() {
        st.running = true;
        st.attempts_per_second = 0;
        st.mining_table = false;
        st.loading_engine = false;
        // A try that failed is in the log: while the miner is on and tries again, the screens show no error.
        st.error = None;
    }
}

/// Mines on a local node until `shutdown` completes or the blocks asked for are published: waits for the node to be in step,
/// mines, pauses when it falls out of step and starts again. The node keeps running between pauses; its owner stops it.
///
/// # Errors
/// The node ended, a template paid another address, or the settings were refused.
pub async fn mine_with_node(
    node: &LocalNode,
    settings: impl Fn() -> anyhow::Result<Settings>,
    shutdown: impl std::future::Future<Output = ()>,
    status: StatusCell,
) -> anyhow::Result<()> {
    let result = follow_and_mine(node, settings, shutdown, &status).await;
    if let Ok(mut st) = status.lock() {
        st.running = false;
        st.attempts_per_second = 0;
    }
    result
}

async fn follow_and_mine(
    node: &LocalNode,
    settings: impl Fn() -> anyhow::Result<Settings>,
    shutdown: impl std::future::Future<Output = ()>,
    status: &StatusCell,
) -> anyhow::Result<()> {
    tokio::pin!(shutdown);
    let mut figures = node.status();
    let mut first = true;
    loop {
        waiting(status);
        tokio::select! {
            r = node.wait_synced(&mut figures) => r?,
            () = &mut shutdown => return Ok(()),
        }
        let mut s = settings()?;
        s.endpoint = node.endpoint().to_owned();
        node.check_endpoint().await?;
        tracing::info!(height = figures.borrow().height, "the local node is in step: mining");
        let paused = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(AtomicBool::new(false));
        let stop = {
            let (paused, asked) = (Arc::clone(&paused), Arc::clone(&asked));
            let (figures, shutdown) = (figures.clone(), &mut shutdown);
            async move {
                tokio::select! {
                    () = shutdown => asked.store(true, Ordering::Relaxed),
                    () = out_of_step(figures) => paused.store(true, Ordering::Relaxed),
                }
            }
        };
        let mined = Box::pin(mine(s, stop, Arc::clone(status))).await;
        // A shutdown that has completed must not be awaited again.
        if asked.load(Ordering::Relaxed) {
            return mined;
        }
        match mined {
            Ok(()) if paused.load(Ordering::Relaxed) => {
                tracing::warn!("mining paused: the local node is not in step with the network");
            }
            Ok(()) => return Ok(()),
            Err(e) if e.downcast_ref::<TemplateRefused>().is_some() => return Err(e),
            // A wrong payout address or setting shows at once; do not retry it for ever.
            Err(e) if first && status.lock().is_ok_and(|st| st.network.is_none()) => return Err(e),
            Err(e) => {
                if figures.borrow().state == NodeState::Stopped {
                    return Err(node.stopped_error());
                }
                tracing::warn!(error = %format!("{e:#}"), "miner stopped; starting again");
                waiting(status);
                tokio::select! {
                    () = tokio::time::sleep(RETRY) => {}
                    () = &mut shutdown => return Ok(()),
                }
            }
        }
        first = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_miner_waiting_to_try_again_is_on_and_shows_no_error() {
        let status = StatusCell::default();
        status.lock().unwrap().error = Some("transport error".into());
        waiting(&status);
        let st = status.lock().unwrap();
        assert!(st.running);
        assert_eq!(st.error, None);
    }

    #[test]
    fn a_status_line_is_read_and_other_output_is_not() {
        let s = NodeStatus::parse("sync state=syncing height=3 best=9 peers=2").unwrap();
        assert_eq!(s, NodeStatus { state: NodeState::Syncing, height: 3, best_height: 9, peers: 2 });
        assert!(s.far_behind());
        assert!(!NodeStatus { height: 6, ..s }.far_behind());
        assert_eq!(NodeStatus::parse("sync state=synced height=9 best=9 peers=1").unwrap().state, NodeState::Synced);
        for bad in
            ["", "initialised x at genesis y", "sync state=ready height=1 best=1 peers=1", "sync state=synced height=1"]
        {
            assert_eq!(NodeStatus::parse(bad), None, "{bad}");
        }
    }

    fn settings(network_dir: &Path) -> NodeSettings {
        NodeSettings {
            binary: PathBuf::from("node"),
            network_dir: network_dir.to_path_buf(),
            data_dir: PathBuf::from("data"),
            peers: Vec::new(),
            listen: None,
            prune: true,
            fast_sync: None,
            genesis_hash: None,
            help: None,
        }
    }

    fn text(s: &NodeSettings) -> String {
        let args = run_arguments(s, Path::new("d"), "127.0.0.1:1".parse().unwrap()).unwrap();
        args.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_node_is_reachable_only_when_asked_and_then_on_its_one_port() {
        let dir = tempfile::tempdir().unwrap();
        let text = |args: Vec<std::ffi::OsString>| {
            args.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
        };
        let grpc = SocketAddr::from(([127, 0, 0, 1], 1));
        let plain = text(run_arguments(&settings(dir.path()), dir.path(), grpc).unwrap());
        for flag in ["--upnp", "--announce-port", "--max-inbound"] {
            assert!(!plain.contains(flag), "{plain}");
        }
        let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let help = HelpSettings { upnp: true, port: free, max_peers: 16, upload_mb_per_hour: 200 };
        let asked = text(help_arguments(help, Ipv4Addr::LOCALHOST).unwrap());
        assert_eq!(
            asked,
            format!(
                "--p2p /ip4/127.0.0.1/tcp/{free} --p2p /ip4/127.0.0.1/udp/{free}/quic-v1 --max-inbound 16 \
                 --serve-limit-mb-per-hour 200 --upnp"
            )
        );
        let by_hand = text(help_arguments(HelpSettings { upnp: false, ..help }, Ipv4Addr::LOCALHOST).unwrap());
        assert!(by_hand.ends_with(&format!("--announce-port {free}")) && !by_hand.contains("--upnp"), "{by_hand}");
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        assert_eq!(help_arguments(HelpSettings { port, ..help }, Ipv4Addr::LOCALHOST), None);
    }

    #[test]
    fn the_network_directory_gives_the_peers_and_the_real_data() {
        let dir = tempfile::tempdir().unwrap();
        // No peer known: the node listens, which makes it ask the DNS seeds.
        assert_eq!(
            text(&settings(dir.path())),
            "run --supervised --data-dir d --grpc 127.0.0.1:1 --p2p /ip4/0.0.0.0/tcp/0 --prune"
        );
        std::fs::write(dir.path().join("peers.txt"), "# seeds\n/ip4/192.0.2.1/tcp/1/p2p/a # one\n\n").unwrap();
        std::fs::create_dir(dir.path().join("real-data")).unwrap();
        let mut s = settings(dir.path());
        s.peers = vec!["/ip4/192.0.2.2/tcp/2/p2p/b".into()];
        s.prune = false;
        let got = text(&s);
        assert!(got.contains("--real-data-dir"), "{got}");
        assert!(got.ends_with("--bootnode /ip4/192.0.2.1/tcp/1/p2p/a --bootnode /ip4/192.0.2.2/tcp/2/p2p/b"), "{got}");
        assert!(!got.contains("--p2p "), "with a known peer the node only connects out: {got}");
        assert!(!got.contains("--entry-list"), "{got}");
        std::fs::write(dir.path().join("fallback-peers.txt"), "").unwrap();
        let got = text(&s);
        assert!(got.contains("--entry-list ") && got.contains("fallback-peers.txt"), "{got}");
    }
}
