//! `swanomaly-desktop-bridge`: development only (ADR 0043). Serves the desktop app's command
//! dispatcher on 127.0.0.1 so the React side can be checked in a browser. Never shipped.
//!
//!   `swanomaly-desktop-bridge --data <dir> [--listen 127.0.0.1:5174] [--origin http://127.0.0.1:5173]`

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use serde_json::Value;
use swanomaly_desktop_core::vault::SecretStore;
use swanomaly_desktop_core::{App, LogBuffer};

struct Bridge {
    app: App,
    origin: String,
}

async fn invoke(
    State(b): State<Arc<Bridge>>,
    headers: HeaderMap,
    Path(cmd): Path<String>,
    Json(args): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if headers.get("origin").and_then(|o| o.to_str().ok()) != Some(b.origin.as_str()) {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "origin not allowed" })));
    }
    match b.app.dispatch(&cmd, args).await {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, Json(serde_json::json!({ "error": e }))),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut data: Option<PathBuf> = None;
    let mut listen: SocketAddr = "127.0.0.1:5174".parse()?;
    let mut origin = "http://127.0.0.1:5173".to_owned();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--data" => data = args.next().map(PathBuf::from),
            "--listen" => listen = args.next().unwrap_or_default().parse()?,
            "--origin" => origin = args.next().unwrap_or_default(),
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    let data = data.ok_or_else(|| anyhow::anyhow!("--data <dir> is required"))?;
    let logs = LogBuffer::default();
    tracing_subscriber::fmt().with_writer(logs.clone()).with_ansi(false).init();
    let app = App::new(data.clone(), SecretStore::Dir(data.join("secrets")), logs);
    let bridge = Arc::new(Bridge { app, origin });
    let router = axum::Router::new().route("/invoke/{cmd}", post(invoke)).with_state(bridge);
    let listener = tokio::net::TcpListener::bind(listen).await?;
    println!("desktop bridge on {listen}");
    axum::serve(listener, router).await?;
    Ok(())
}
