//! Watched-address notifications (§17.4, ADR 0042): follows the public API block by block and
//! pushes "payment received" to the phones that watch a recipient. The visible text carries no
//! amount and no address.

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::store::{Platform, RelayLimits, Store};

/// A notification to deliver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notification {
    /// Push platform.
    pub platform: Platform,
    /// Device push token.
    pub token: String,
    /// Visible title.
    pub title: String,
    /// Visible text (no amount, no address).
    pub body: String,
    /// The block, for the app to open.
    pub height: u64,
}

/// Delivers notifications (APNs and FCM adapters come with the founder's accounts, ADR 0042).
pub trait Pusher: Send + Sync {
    /// Sends one notification.
    ///
    /// # Errors
    /// When delivery fails.
    fn push(&self, n: &Notification) -> anyhow::Result<()>;
}

/// Writes one JSON line per notification (development and the devnet check). The push token is
/// shortened to its first 8 characters.
pub struct LogPusher {
    out: Mutex<Box<dyn Write + Send>>,
}

impl LogPusher {
    /// A pusher writing to `out`.
    #[must_use]
    pub fn new(out: Box<dyn Write + Send>) -> LogPusher {
        LogPusher { out: Mutex::new(out) }
    }
}

impl Pusher for LogPusher {
    fn push(&self, n: &Notification) -> anyhow::Result<()> {
        let mut shown = n.clone();
        shown.token = n.token.chars().take(8).collect();
        let mut out = self.out.lock().map_err(|_| anyhow::anyhow!("lock poisoned"))?;
        writeln!(out, "{}", serde_json::to_string(&shown)?)?;
        out.flush()?;
        Ok(())
    }
}

#[derive(Deserialize)]
struct Status {
    height: u64,
}

#[derive(Deserialize)]
struct Tx {
    recipient: Option<String>,
}

#[derive(Deserialize)]
struct Detail {
    transactions: Vec<Tx>,
}

fn get<T: serde::de::DeserializeOwned>(url: &str) -> anyhow::Result<T> {
    let body = ureq::get(url).call()?.body_mut().read_to_string()?;
    Ok(serde_json::from_str(&body)?)
}

/// The notifications for one block.
///
/// # Errors
/// When the store fails.
pub async fn notifications_for(
    store: &Store,
    limits: &RelayLimits,
    height: u64,
    recipients: &BTreeSet<String>,
) -> anyhow::Result<Vec<Notification>> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for address in recipients {
        for w in store.watchers_of(address, limits).await? {
            if seen.insert(w.token.clone()) {
                out.push(Notification {
                    platform: w.platform,
                    token: w.token,
                    title: "Payment received".into(),
                    body: format!("A watched address received a payment in block {height}."),
                    height,
                });
            }
        }
    }
    Ok(out)
}

async fn fetch<T: serde::de::DeserializeOwned + Send + 'static>(url: String) -> anyhow::Result<T> {
    tokio::task::spawn_blocking(move || get::<T>(&url)).await?
}

/// Notifies the watchers of block `h`'s recipients.
async fn scan_block(api: &str, relay: &crate::server::Relay, pusher: &dyn Pusher, h: u64) -> anyhow::Result<()> {
    let detail: Detail = fetch(format!("{api}/v1/blocks/{h}")).await?;
    let recipients: BTreeSet<String> = detail.transactions.into_iter().filter_map(|t| t.recipient).collect();
    for n in &notifications_for(&relay.store, &relay.limits, h, &recipients).await? {
        if let Err(e) = pusher.push(n) {
            tracing::warn!("push failed: {e}");
        }
    }
    Ok(())
}

/// Follows the public API at `api` from its current tip and pushes notifications, forever.
pub async fn follow(api: String, relay: Arc<crate::server::Relay>, pusher: Arc<dyn Pusher>, every: Duration) {
    let mut next: Option<u64> = None;
    loop {
        match fetch::<Status>(format!("{api}/v1/status")).await {
            Ok(status) => {
                let start = *next.get_or_insert(status.height.saturating_add(1));
                for h in start..=status.height {
                    if let Err(e) = scan_block(&api, &relay, pusher.as_ref(), h).await {
                        tracing::warn!("block {h}: {e}");
                        break;
                    }
                    next = Some(h + 1);
                }
            }
            Err(e) => tracing::debug!("public API unreachable: {e}"),
        }
        tokio::time::sleep(every).await;
    }
}
