//! `swanomaly-public-api`: the public API over the explorer's Postgres and a node (§18.1, ADR 0040).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;

use swanomaly_indexer::Store;
use swanomaly_indexer::pg::PgStore;
use swanomaly_public_api::{Api, ApiOptions, StreamLimits, metrics_router, router, spawn_tip_watcher};
use swanomaly_public_api::{cache::CachedNode, node::GrpcNode};
use swanomaly_rpc::proxy::TrustedProxies;
use swanomaly_rpc::silent::Guard;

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
    /// Reverse proxies (address or network, repeatable or comma-separated) whose `X-Forwarded-For` is believed: the rate limit and the
    /// stream cap then count the client of the proxy, not the proxy. Empty (the default): the socket peer is the client, and the header
    /// is ignored. Never list an address that clients can reach directly.
    #[arg(long = "trusted-proxy", value_delimiter = ',')]
    trusted_proxies: Vec<String>,
    /// Open `/v1/stream` sockets in total.
    #[arg(long, default_value_t = 2_000)]
    max_streams: usize,
    /// Open `/v1/stream` sockets per client address.
    #[arg(long, default_value_t = 8)]
    max_streams_per_ip: usize,
    /// A stream silent for this many seconds (pings are every 30 s) is closed.
    #[arg(long, default_value_t = 90)]
    stream_idle_seconds: u64,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cli = Cli::parse();
    // The database client is synchronous and runs a runtime of its own: it is opened before this one starts and closed after it ends.
    // Dropped inside, it panics, and a start-up error such as "address in use" was lost in that panic.
    let store: Arc<dyn Store> = Arc::new(PgStore::connect_read_only(&cli.database)?);
    let runtime = tokio::runtime::Runtime::new()?;
    let result = runtime.block_on(serve(cli, Arc::clone(&store)));
    drop(runtime);
    drop(store);
    result
}

async fn serve(cli: Cli, store: Arc<dyn Store>) -> anyhow::Result<()> {
    let options = ApiOptions {
        trusted_proxies: TrustedProxies::parse(&cli.trusted_proxies)?,
        streams: StreamLimits {
            max_total: cli.max_streams,
            max_per_ip: cli.max_streams_per_ip,
            idle_timeout: Duration::from_secs(cli.stream_idle_seconds.max(1)),
            ..StreamLimits::default()
        },
    };
    let api = Api::with_options(
        store,
        Arc::new(CachedNode::new(Arc::new(GrpcNode::new(&cli.node)?))),
        cli.burst,
        cli.per_second,
        options,
    );
    if let Some(file) = cli.contribution_file.clone() {
        api.publish_contribution(file);
    }
    spawn_tip_watcher(Arc::clone(&api), Duration::from_millis(250));
    if let Some(addr) = cli.metrics {
        let metrics_listener = tokio::net::TcpListener::bind(addr).await?;
        let metrics_api = Arc::clone(&api);
        tracing::info!(%addr, "metrics listening");
        tokio::spawn(async move {
            if let Err(e) = Guard::default().serve_http(metrics_listener, metrics_router(metrics_api)).await {
                tracing::error!(error = %e, "metrics server stopped");
            }
        });
    }
    let listener = tokio::net::TcpListener::bind(cli.listen).await?;
    tracing::info!(listen = %cli.listen, "public API listening");
    // Silent connections are closed; the streams ping their clients (`StreamLimits`), so a live one is never silent.
    Guard::default().serve_http(listener, router(api)).await?;
    Ok(())
}
