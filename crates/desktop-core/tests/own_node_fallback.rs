//! The app's own node with a remote one standing in, against real programs. Ignored unless asked for:
//!
//! ```text
//! SWE_REMOTE=http://seed:18545 SWANOMALY_NODE_BIN=/path/swanomaly-node SWANOMALY_NETWORK_DIR=/path/net \
//!     cargo test -p swanomaly-desktop-core --test own_node_fallback -- --ignored --nocapture
//! ```
//!
//! `SWE_REMOTE` is a devnet node that already has blocks; the network folder holds its `genesis.json` and a `peers.txt` with its
//! p2p address. With `SWANOMALY_NODE_BIN` naming a file that is not there, set `SWE_NO_OWN_NODE=1`. With `SWE_KILL=1` (Linux,
//! where the only supervised node is this test's) the own node is killed once mined on: the remote one stands in and the app
//! starts its node again. With `SWE_NO_ENGINE=1` (a network whose tables need signed packages that are not there) the miner is
//! taken to be mining once it has its node's chain: what is followed is which node it is on, not the attempts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use swanomaly_desktop_core::vault::SecretStore;
use swanomaly_desktop_core::{App, AppConfig, LogBuffer};

/// A devnet address to pay (the vector shared by the wallets).
const PAYOUT: &str = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh";

/// Follows the state until `done`, printing it when it changes.
async fn until(app: &App, what: &str, limit: u64, done: impl Fn(&Value) -> bool) -> Value {
    let asked = Instant::now();
    let mut last = String::new();
    loop {
        let state = app.dispatch("state", json!(null)).await.unwrap();
        let line = format!(
            "local_node={} running={} network={} error={}",
            state["local_node"], state["miner"]["running"], state["miner"]["network"], state["miner"]["error"]
        );
        if line != last {
            println!("{:>6.1}s {line} attempts={}", asked.elapsed().as_secs_f64(), state["miner"]["attempts"]);
            last = line;
        }
        if done(&state) {
            println!("{:>6.1}s reached: {what}", asked.elapsed().as_secs_f64());
            return state;
        }
        assert!(asked.elapsed() < Duration::from_secs(limit), "never reached: {what}");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn mining(state: &Value) -> bool {
    let working = if std::env::var_os("SWE_NO_ENGINE").is_some() {
        state["miner"]["network"].is_string()
    } else {
        state["miner"]["attempts"].as_u64().is_some_and(|n| n > 0)
    };
    state["miner"]["running"] == true && working
}

#[tokio::test]
#[ignore = "needs a running node, the node program and a network folder (see the module documentation)"]
async fn the_remote_node_stands_in_for_the_own_node() {
    let remote = std::env::var("SWE_REMOTE").expect("SWE_REMOTE");
    let dir = std::env::temp_dir().join(format!("own-node-fallback-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let first = AppConfig { network: "devnet".into(), node: remote, local_node: true, ..AppConfig::default() };
    let app = App::with_default(dir.clone(), SecretStore::Dir(dir.join("secrets")), LogBuffer::default(), first);
    app.dispatch("wallet_payout_only", json!({ "address": PAYOUT })).await.unwrap();
    app.dispatch("miner_start", json!(null)).await.unwrap();

    let remote_mining =
        until(&app, "mining through the remote node", 90, |s| s["local_node"]["fallback"] == true && mining(s)).await;
    if std::env::var_os("SWE_NO_OWN_NODE").is_some() {
        assert_eq!(remote_mining["local_node"]["state"], "stopped");
        tokio::time::sleep(Duration::from_secs(10)).await;
        until(&app, "still mining remotely", 5, |s| s["local_node"]["fallback"] == true && mining(s)).await;
    } else {
        until(&app, "mining on the own node", 600, |s| {
            s["local_node"]["fallback"] == false && s["local_node"]["state"] == "synced" && mining(s)
        })
        .await;
        tokio::time::sleep(Duration::from_secs(20)).await;
        until(&app, "still on the own node", 5, |s| s["local_node"]["fallback"] == false && mining(s)).await;
        if std::env::var_os("SWE_KILL").is_some() {
            let killed = std::process::Command::new("pkill").args(["-9", "-f", "run --supervised"]).status().unwrap();
            assert!(killed.success(), "no supervised node to kill");
            until(&app, "back on the remote node", 60, |s| s["local_node"]["fallback"] == true && mining(s)).await;
            until(&app, "mining on the own node again", 600, |s| {
                s["local_node"]["fallback"] == false && s["local_node"]["state"] == "synced" && mining(s)
            })
            .await;
        }
    }

    app.dispatch("miner_stop", json!(null)).await.unwrap();
    until(&app, "stopped", 60, |s| s["miner"]["running"] == false && s["local_node"].is_null()).await;
    let _ = std::fs::remove_dir_all(dir);
}
