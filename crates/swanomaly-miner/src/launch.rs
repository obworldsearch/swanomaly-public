//! The public mainnet's addresses and package key, for the programs that join it: the command-line miner and the desktop app.
//! All four are public values. A test build passes its own at build time, together with a test network
//! (`tools/test-network.sh`); every real build leaves those variables unset.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::OnceLock;
use std::time::Duration;
use swanomaly_primitives::Network;
use swanomaly_rpc::grpc::pb;
use swanomaly_rpc::grpc::pb::node_client::NodeClient;

/// The public node of the mainnet.
pub const LAUNCH_NODE: &str = "https://node-us-central.swanomaly.org";
/// The public nodes of the mainnet, one per server. A miner set to [`LAUNCH_NODE`] (the default) uses all of them: each run picks one at
/// random, so that miners spread over the servers, and goes to the next when that one is down, refuses work or falls behind (see
/// [`node_to_dial`] and [`left_behind`]).
pub const LAUNCH_NODES: [&str; 4] = [
    LAUNCH_NODE,
    "https://node-us-east.swanomaly.org",
    "https://node-uk.swanomaly.org",
    "https://node-japan.swanomaly.org",
];
/// The public API of the mainnet (balance, history, broadcast).
pub const LAUNCH_API: &str = "https://api.swanomaly.org";
/// Where the mainnet serves its signed table packages.
pub const LAUNCH_PACKAGES: &str = "https://swanomaly.org/packages";
/// The second copy of the same signed packages, on another server: tried when [`LAUNCH_PACKAGES`] gives nothing usable.
pub const LAUNCH_PACKAGES_SECOND: &str = "https://node-us-east.swanomaly.org/packages";
/// The public key (hex) the mainnet packages are signed with: the public half of the founder's mainnet release key
/// (`tools/make-release-key.sh`).
pub const LAUNCH_RELEASE_KEY: &str = "4fa1afae038876e113e212edcf5e5432f70022f2bee503cb2996a00be0ecc5c1";

// `Option` on purpose: the callers report a value that is missing.
#[allow(clippy::unnecessary_wraps, reason = "the callers treat each launch value as possibly missing")]
const fn value(test: Option<&'static str>, launch: &'static str) -> Option<&'static str> {
    match test {
        Some(test) => Some(test),
        None => Some(launch),
    }
}

/// [`LAUNCH_NODE`] as this build holds it.
pub const MAINNET_NODE: Option<&str> = value(option_env!("SWANOMALY_TEST_MAINNET_NODE"), LAUNCH_NODE);
/// [`LAUNCH_NODES`] as this build holds them. A test build names its own, comma separated (`SWANOMALY_TEST_MAINNET_NODES`), or none.
#[must_use]
pub fn mainnet_nodes() -> Vec<&'static str> {
    match option_env!("SWANOMALY_TEST_MAINNET_NODE") {
        None => LAUNCH_NODES.to_vec(),
        Some(_) => option_env!("SWANOMALY_TEST_MAINNET_NODES").map_or_else(Vec::new, |list| list.split(',').collect()),
    }
}

/// A random number drawn once per process: the order in which this run tries the public nodes.
#[must_use]
pub fn run_seed() -> u64 {
    static SEED: OnceLock<u64> = OnceLock::new();
    // The standard library seeds its hashers from the operating system: enough to spread miners, and no dependency.
    *SEED.get_or_init(|| RandomState::new().hash_one(std::process::id()))
}

/// How many nodes a miner set to `endpoint` has to try.
#[must_use]
pub fn nodes_to_try(nodes: &[&str], endpoint: &str) -> usize {
    if nodes.first() == Some(&endpoint) { nodes.len() } else { 1 }
}

/// The node to dial on attempt `attempt` (from 0; one more after each lost or failed connection). A miner set to the first of `nodes` uses
/// them all, in an order shuffled by `seed`: the miners of a node that goes down spread over all the others. Any other endpoint was chosen
/// by the person and is the only one.
#[must_use]
pub fn node_to_dial(nodes: &[&str], endpoint: &str, seed: u64, attempt: usize) -> String {
    if nodes_to_try(nodes, endpoint) == 1 {
        return endpoint.to_owned();
    }
    let mut order = nodes.to_vec();
    let mut state = seed;
    for last in (1..order.len()).rev() {
        // splitmix64
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        order.swap(last, usize::try_from(z % (last as u64 + 1)).unwrap_or(0));
    }
    order[attempt % order.len()].to_owned()
}

/// The first pause before a lost or refused connection is tried again, in seconds; it doubles up to [`RECONNECT_PAUSE_MAX`].
pub const RECONNECT_PAUSE: u64 = 2;
/// The longest such pause.
pub const RECONNECT_PAUSE_MAX: u64 = 30;

/// How long to wait before the next connection, and in `pause` the wait after that one. `had_work`: the connection that ended had received
/// work.
#[must_use]
pub fn reconnect_pause(pause: &mut u64, had_work: bool) -> Duration {
    if had_work {
        *pause = RECONNECT_PAUSE;
    }
    let now = *pause;
    *pause = (now * 2).min(RECONNECT_PAUSE_MAX);
    Duration::from_secs(now)
}

/// Whether `e`, from a connection to the pool at `endpoint`, says that the pool could not be reached: no connection could be opened, or
/// the answer was that the service is not available or did not come in time. A miner for a pool waits and tries again then, also before its
/// first connection: its pool may start after the rig, or be restarting. A URL that cannot be dialled and a refusal are not this.
#[must_use]
pub fn pool_unreachable(endpoint: &str, e: &anyhow::Error) -> bool {
    use tonic::Code::{Cancelled, DeadlineExceeded, Unavailable};
    let dialable = (endpoint.starts_with("http://") || endpoint.starts_with("https://"))
        && tonic::transport::Endpoint::from_shared(endpoint.to_owned()).is_ok();
    dialable
        && e.chain().any(|cause| {
            cause.is::<tonic::transport::Error>()
                || cause
                    .downcast_ref::<tonic::Status>()
                    .is_some_and(|s| matches!(s.code(), Unavailable | DeadlineExceeded | Cancelled))
        })
}

/// A node this many blocks under another public node is left, as a node holds its own work back when it is that far behind its peers.
pub const LAG_BLOCKS: u64 = 3;

/// How often a miner on a public node compares it with another one.
pub const LAG_CHECK_EVERY: Duration = Duration::from_secs(60);

/// True when a node at height `own` should be left for one at height `other`.
#[must_use]
pub const fn lags(own: u64, other: u64) -> bool {
    other > own.saturating_add(LAG_BLOCKS)
}

async fn height_of(url: &str) -> Option<u64> {
    let ask = async {
        let channel = crate::connect_channel(url).await.ok()?;
        let info = NodeClient::new(channel).get_network_info(pb::Empty {}).await.ok()?;
        Some(info.into_inner().height)
    };
    tokio::time::timeout(Duration::from_secs(5), ask).await.ok().flatten()
}

/// Returns when `current`, one of `nodes`, was twice in a row more than [`LAG_BLOCKS`] blocks under another of them (one other node is
/// asked each time, in turn). A node that stopped following the chain still hands out work when it does not know it: mining on it is lost
/// work. Never returns for a node that is not one of `nodes`; a node that cannot be reached is the connection's matter, not this one's.
pub async fn left_behind(nodes: &[&str], current: &str, every: Duration) {
    if nodes.len() < 2 || !nodes.contains(&current) {
        return std::future::pending().await;
    }
    let others: Vec<&str> = nodes.iter().copied().filter(|n| *n != current).collect();
    let mut ahead: Option<&str> = None;
    let mut signs = 0;
    let mut turn = 0;
    loop {
        tokio::time::sleep(every).await;
        let Some(own) = height_of(current).await else {
            (ahead, signs) = (None, 0);
            continue;
        };
        // After a first sign of lag the same node is asked again; a node that does not answer is passed over at once.
        let mut answer = None;
        for _ in 0..=others.len() {
            let other = ahead.take().unwrap_or_else(|| {
                turn += 1;
                others[turn % others.len()]
            });
            if let Some(height) = height_of(other).await {
                answer = Some((other, height));
                break;
            }
        }
        let Some((other, theirs)) = answer else { continue };
        if lags(own, theirs) {
            signs += 1;
            if signs > 1 {
                return;
            }
            ahead = Some(other);
        } else {
            signs = 0;
        }
    }
}

/// [`LAUNCH_API`] as this build holds it.
pub const MAINNET_API: Option<&str> = value(option_env!("SWANOMALY_TEST_MAINNET_API"), LAUNCH_API);
/// [`LAUNCH_PACKAGES`] as this build holds it.
pub const MAINNET_PACKAGES: Option<&str> = value(option_env!("SWANOMALY_TEST_MAINNET_PACKAGES"), LAUNCH_PACKAGES);
/// The package sources of the mainnet as this build holds them, in the order they are tried. A test build has only its own.
#[must_use]
pub fn mainnet_package_sources() -> Vec<&'static str> {
    match option_env!("SWANOMALY_TEST_MAINNET_PACKAGES") {
        None => vec![LAUNCH_PACKAGES, LAUNCH_PACKAGES_SECOND],
        Some(test) => vec![test],
    }
}
/// [`LAUNCH_RELEASE_KEY`] as this build holds it.
pub const MAINNET_RELEASE_KEY: Option<&str> = value(option_env!("SWANOMALY_TEST_RELEASE_KEY"), LAUNCH_RELEASE_KEY);

/// The package sources and release key a miner uses on `network`: on the mainnet, the public sources and key stand in for
/// whichever the person did not give (on a command line or in a configuration file). Other networks are left as given.
#[must_use]
pub fn package_defaults(
    network: Network,
    mut sources: Vec<String>,
    release_key: Option<[u8; 32]>,
) -> (Vec<String>, Option<[u8; 32]>) {
    if network != Network::Mainnet {
        return (sources, release_key);
    }
    if sources.is_empty() {
        sources.extend(mainnet_package_sources().into_iter().map(str::to_owned));
    }
    let release_key = release_key.or_else(|| MAINNET_RELEASE_KEY.and_then(|k| hex::decode(k).ok()?.try_into().ok()));
    (sources, release_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mainnet_miner_with_no_flag_takes_the_public_source_and_key() {
        let (sources, key) = package_defaults(Network::Mainnet, Vec::new(), None);
        assert_eq!(sources, mainnet_package_sources());
        assert_eq!(
            sources,
            [LAUNCH_PACKAGES, LAUNCH_PACKAGES_SECOND],
            "the main source first, then the copy on another server"
        );
        assert_eq!(hex::encode(key.unwrap()), MAINNET_RELEASE_KEY.unwrap());
    }

    #[test]
    fn what_the_person_gave_is_kept() {
        let given = vec!["file:///mirror".to_owned()];
        assert_eq!(package_defaults(Network::Mainnet, given.clone(), Some([7; 32])), (given.clone(), Some([7; 32])));
        let (sources, key) = package_defaults(Network::Mainnet, given.clone(), None);
        assert_eq!((sources, key.is_some()), (given, true));
        let (sources, key) = package_defaults(Network::Mainnet, Vec::new(), Some([7; 32]));
        assert_eq!((sources.len(), key), (2, Some([7; 32])));
    }

    #[test]
    fn other_networks_are_left_as_given() {
        for network in [Network::Testnet, Network::Devnet] {
            assert_eq!(package_defaults(network, Vec::new(), None), (Vec::new(), None));
        }
    }

    /// How many of `runs` miners are on each of four nodes, each one dialling its first choice that is not `down`.
    fn spread(nodes: &[&str; 4], runs: u64, down: Option<&str>) -> Vec<usize> {
        let mut on = [0usize; 4];
        for seed in 0..runs {
            let dialled = (0..4)
                .map(|attempt| node_to_dial(nodes, nodes[0], seed, attempt))
                .find(|n| Some(n.as_str()) != down)
                .unwrap_or_default();
            if let Some(i) = nodes.iter().position(|n| *n == dialled) {
                on[i] += 1;
            }
        }
        on.to_vec()
    }

    #[test]
    fn miners_spread_over_the_public_nodes_and_over_the_others_when_one_is_down() {
        let nodes = ["https://a.example", "https://b.example", "https://c.example", "https://d.example"];
        let all = spread(&nodes, 10_000, None);
        assert_eq!(all.iter().sum::<usize>(), 10_000);
        assert!(all.iter().all(|n| (2_300..=2_700).contains(n)), "{all:?}");
        // The default node down: its miners go to the three others, a third each, not all to the next one.
        let without = spread(&nodes, 10_000, Some(nodes[0]));
        assert_eq!(without[0], 0);
        assert!(without[1..].iter().all(|n| (3_100..=3_570).contains(n)), "{without:?}");
    }

    #[tokio::test]
    async fn a_pool_that_cannot_be_reached_is_waited_for_and_a_mistake_is_not() {
        use anyhow::Context as _;
        // A port that was free a moment ago: the connection is refused.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}");
        let refused = crate::connect_channel(&url).await.with_context(|| format!("connecting to {url}")).unwrap_err();
        assert!(pool_unreachable(&url, &refused), "{refused:#}");
        for code in [tonic::Code::Unavailable, tonic::Code::DeadlineExceeded, tonic::Code::Cancelled] {
            assert!(pool_unreachable(&url, &anyhow::Error::new(tonic::Status::new(code, "not now")).context("asking")));
        }
        // What waiting would not repair.
        assert!(!pool_unreachable(&url, &anyhow::Error::new(tonic::Status::invalid_argument("not an address"))));
        assert!(!pool_unreachable(&url, &anyhow::anyhow!("unknown chain id")));
        assert!(!pool_unreachable(&format!("127.0.0.1:{port}"), &refused), "a URL with no scheme is a mistake");
        assert!(!pool_unreachable("http://not a host", &refused));
    }

    #[test]
    fn a_miner_that_had_work_reconnects_at_once() {
        let mut pause = RECONNECT_PAUSE;
        let waits: Vec<u64> = (0..6).map(|_| reconnect_pause(&mut pause, false).as_secs()).collect();
        assert_eq!(waits, [2, 4, 8, 16, 30, 30], "a node that gives nothing is asked less and less often");
        assert_eq!(reconnect_pause(&mut pause, true).as_secs(), 2, "a session that had work starts the pauses again");
        assert_eq!(reconnect_pause(&mut pause, false).as_secs(), 4);
    }

    #[test]
    fn a_run_tries_every_node_and_keeps_a_node_the_person_chose() {
        let nodes = ["https://a.example", "https://b.example", "https://c.example", "https://d.example"];
        let tried: std::collections::BTreeSet<_> = (0..4).map(|i| node_to_dial(&nodes, nodes[0], 7, i)).collect();
        assert_eq!(tried.len(), 4);
        assert_eq!(node_to_dial(&nodes, nodes[0], 7, 0), node_to_dial(&nodes, nodes[0], 7, 4));
        assert_eq!(run_seed(), run_seed());
        // Also when it is one of the public nodes that is not the default.
        assert_eq!(node_to_dial(&nodes, "http://127.0.0.1:18546", 7, 1), "http://127.0.0.1:18546");
        assert_eq!(node_to_dial(&nodes, nodes[1], 7, 1), nodes[1]);
        assert_eq!(
            (nodes_to_try(&nodes, nodes[0]), nodes_to_try(&nodes, nodes[1]), nodes_to_try(&[], nodes[0])),
            (4, 1, 1)
        );
        assert!(!lags(100, 103) && lags(100, 104) && !lags(100, 90));
    }

    #[test]
    fn the_deploy_publishes_the_node_names_the_programs_dial() {
        // Read when the test runs, not at compile time: the public repository does not carry the server configuration.
        let deploy = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy");
        if !deploy.is_dir() {
            return;
        }
        let defaults = std::fs::read_to_string(deploy.join("ansible/roles/reverse_proxy/defaults/main.yml"))
            .expect("reverse proxy defaults");
        let listed =
            defaults.lines().find_map(|l| l.strip_prefix("swanomaly_public_node_hosts: [")).unwrap_or_default();
        let listed: std::collections::BTreeSet<String> =
            listed.trim_end_matches(']').split(", ").map(|h| format!("https://node-{h}.swanomaly.org")).collect();
        assert_eq!(listed, LAUNCH_NODES.iter().map(ToString::to_string).collect());
    }

    #[test]
    fn the_launch_values_are_https_and_the_key_reads() {
        for url in LAUNCH_NODES {
            assert!(url.starts_with("https://"), "{url}");
        }
        for url in [LAUNCH_NODE, LAUNCH_API, LAUNCH_PACKAGES, LAUNCH_PACKAGES_SECOND] {
            assert!(url.starts_with("https://"), "{url}");
        }
        assert_eq!(hex::decode(LAUNCH_RELEASE_KEY).map(|k| k.len()), Ok(32));
    }
}
