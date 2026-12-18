//! `swanomaly-indexer`: follows a node and keeps the explorer's Postgres in step with its best chain
//! (§18.1, ADR 0040). Blocking by design (the Postgres client is synchronous).

use std::time::Duration;

use clap::Parser;

use swanomaly_indexer::node::GrpcSource;
use swanomaly_indexer::pg::PgStore;
use swanomaly_indexer::sync;

/// Command line.
#[derive(Parser)]
#[command(name = "swanomaly-indexer", version, about = "Indexes the public chain data into Postgres")]
struct Cli {
    /// Node gRPC endpoint (an archive node).
    #[arg(long)]
    node: String,
    /// Explorer Postgres (`host=… user=… dbname=…`).
    #[arg(long)]
    database: String,
    /// Milliseconds between tip checks.
    #[arg(long, default_value_t = 500)]
    poll_ms: u64,
    /// Sync once to the current tip and exit.
    #[arg(long)]
    once: bool,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cli = Cli::parse();
    let store = PgStore::connect(&cli.database)?;
    let source = GrpcSource::connect(&cli.node)?;
    tracing::info!(network = ?source.network(), "indexer following");
    loop {
        match sync(&source, &store) {
            Ok(r) if r.appended > 0 || r.rolled_back > 0 => {
                tracing::info!(appended = r.appended, rolled_back = r.rolled_back, "indexer synced");
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "indexer sync failed; retrying"),
        }
        if cli.once {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(cli.poll_ms));
    }
}
