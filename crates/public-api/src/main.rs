//! `swanomaly-public-api`: the public API over the explorer's Postgres and a node (§18.1, ADR 0040).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;

use swanomaly_indexer::Store;
use swanomaly_indexer::pg::PgStore;
use swanomaly_public_api::{Api, metrics_router, router, spawn_tip_watcher};
use swanomaly_public_api::{cache::CachedNode, node::GrpcNode};

/// Command line.
#[derive(Parser)]
#[command(name = "swanomaly-public-api", version, about = "Public REST, GraphQL and WebSocket API")]
struct Cli {
    /// Listen address.
    #[arg(long)]
    listen: SocketAddr,
    /// Explorer Postgres written by the indexer.
    #[arg(long)]
    database: String,
    /// Node gRPC endpoint (accounts, broadcast).
    #[arg(long)]
    node: String,
    /// The contribution summary to publish (ADR 0107), written on the private side by
    /// `swanomaly-contribution`. Founder only; without it nothing is published.
    #[arg(long)]
    contribution_file: Option<std::path::PathBuf>,
    /// Rate limit per client IP: burst.
    #[arg(long, default_value_t = 120)]
    burst: u32,
    /// Rate limit per client IP: requests per second.
    #[arg(long, default_value_t = 30)]
    per_second: u32,
    /// Prometheus metrics listen address (keep it on loopback or `WireGuard`).
    #[arg(long)]
    metrics: Option<SocketAddr>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cli = Cli::parse();
    let db = cli.database.clone();
    let store: Arc<dyn Store> = Arc::new(tokio::task::spawn_blocking(move || PgStore::connect_read_only(&db)).await??);
    let api =
        Api::new(store, Arc::new(CachedNode::new(Arc::new(GrpcNode::new(&cli.node)?))), cli.burst, cli.per_second);
    if let Some(file) = cli.contribution_file.clone() {
        api.publish_contribution(file);
    }
    spawn_tip_watcher(Arc::clone(&api), Duration::from_millis(250));
    if let Some(addr) = cli.metrics {
        let metrics_listener = tokio::net::TcpListener::bind(addr).await?;
        let metrics_api = Arc::clone(&api);
        tracing::info!(%addr, "metrics listening");
        tokio::spawn(async move {
            if let Err(e) = axum::serve(metrics_listener, metrics_router(metrics_api)).await {
                tracing::error!(error = %e, "metrics server stopped");
            }
        });
    }
    let listener = tokio::net::TcpListener::bind(cli.listen).await?;
    tracing::info!(listen = %cli.listen, "public API listening");
    axum::serve(listener, router(api).into_make_service_with_connect_info::<SocketAddr>()).await?;
    Ok(())
}
