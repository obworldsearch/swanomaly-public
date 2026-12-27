//! Prometheus metrics of the node (`deploy/monitoring/MISSING-METRICS.md`), served on a separate
//! listener (`--metrics`, loopback or `WireGuard` only) as `GET /metrics`. Only public chain facts
//! and infrastructure counts (master brief rule 2).

use std::net::SocketAddr;
use std::sync::atomic::Ordering;

use swanomaly_metrics::{CONTENT_TYPE, Counter, Exposition};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::chain::{Accepted, ChainError};
use crate::service::Shared;
use crate::share_gate::Turned;

/// Counters updated as the node runs.
#[derive(Debug, Default)]
pub struct NodeMetrics {
    extended: Counter,
    reorganised: Counter,
    side_chain: Counter,
    already_known: Counter,
    orphan: Counter,
    rejected: Counter,
    shares_busy: Counter,
    shares_slowed: Counter,
    shares_left_aside: Counter,
}

impl NodeMetrics {
    /// Records the outcome of one block acceptance.
    pub fn record(&self, outcome: &Result<Accepted, ChainError>) {
        match outcome {
            Ok(Accepted::Extended { .. }) => self.extended.inc(),
            Ok(Accepted::Reorganised { .. }) => self.reorganised.inc(),
            Ok(Accepted::SideChain { .. }) => self.side_chain.inc(),
            Ok(Accepted::AlreadyKnown) => self.already_known.inc(),
            Ok(Accepted::Orphan { .. }) => self.orphan.inc(),
            Err(_) => self.rejected.inc(),
        }
    }

    /// Records an RPC share turned away before its replay.
    pub(crate) fn share_turned_away(&self, why: Turned) {
        match why {
            Turned::Busy => self.shares_busy.inc(),
            Turned::Banned => self.shares_slowed.inc(),
        }
    }

    /// Records a share from the network that was not queued.
    pub(crate) fn share_left_aside(&self) {
        self.shares_left_aside.inc();
    }
}

/// The exposition document for `shared`.
#[must_use]
pub fn render(shared: &Shared) -> String {
    let m = shared.metrics();
    let mut e = Exposition::new();
    e.counter(
        "swanomaly_node_blocks_accepted_total",
        "Blocks accepted, by outcome.",
        &[
            (&[("kind", "extended")], m.extended.get()),
            (&[("kind", "reorganised")], m.reorganised.get()),
            (&[("kind", "side_chain")], m.side_chain.get()),
            (&[("kind", "already_known")], m.already_known.get()),
            (&[("kind", "orphan")], m.orphan.get()),
        ],
    );
    e.counter("swanomaly_node_blocks_rejected_total", "Blocks refused by validation.", &[(&[], m.rejected.get())]);
    e.counter(
        "swanomaly_node_shares_turned_away_total",
        "Shares not checked, by reason: RPC callers told the node is busy or their address is slowed, network shares not queued.",
        &[
            (&[("reason", "busy")], m.shares_busy.get()),
            (&[("reason", "slowed_source")], m.shares_slowed.get()),
            (&[("reason", "network_left_aside")], m.shares_left_aside.get()),
        ],
    );
    if let Some(s) = shared.snapshot_for_metrics() {
        e.gauge("swanomaly_node_chain_height", "Height of the best chain tip.", &[(&[], s.height)]);
        e.gauge(
            "swanomaly_node_tip_timestamp_seconds",
            "Header timestamp of the best chain tip (Unix seconds).",
            &[(&[], s.tip_timestamp)],
        );
        e.gauge(
            "swanomaly_node_mempool_transactions",
            "Transactions in the mempool.",
            &[(&[], s.mempool_transactions)],
        );
        e.gauge("swanomaly_node_mempool_bytes", "Serialised bytes in the mempool.", &[(&[], s.mempool_bytes)]);
    }
    e.gauge(
        "swanomaly_node_peers",
        "Connected peers.",
        &[(&[], i64::try_from(shared.peer_count().load(Ordering::Relaxed)).unwrap_or(i64::MAX))],
    );
    e.finish()
}

/// Public chain facts read for one scrape.
#[derive(Debug, Clone, Copy)]
pub struct Snapshot {
    /// Tip height.
    pub height: i64,
    /// Tip timestamp.
    pub tip_timestamp: i64,
    /// Mempool transactions.
    pub mempool_transactions: i64,
    /// Mempool bytes.
    pub mempool_bytes: i64,
}

/// Serves `GET /metrics` on `addr` (a minimal HTTP/1.1 responder: one request per connection).
pub async fn serve(shared: Shared, addr: SocketAddr) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "metrics listening");
    loop {
        let (mut socket, _) = listener.accept().await?;
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 2_048];
            let Ok(Ok(n)) = tokio::time::timeout(std::time::Duration::from_secs(5), socket.read(&mut buf)).await else {
                return;
            };
            let request = buf.get(..n).unwrap_or_default();
            let ok = request.starts_with(b"GET /metrics ") || request.starts_with(b"GET /metrics?");
            let (status, kind, body) = if ok {
                ("200 OK", CONTENT_TYPE, render(&shared))
            } else {
                ("404 Not Found", "text/plain; charset=utf-8", "not found\n".to_string())
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(body.as_bytes()).await;
            let _ = socket.shutdown().await;
        });
    }
}
