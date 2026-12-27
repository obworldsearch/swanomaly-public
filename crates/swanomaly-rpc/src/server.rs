//! HTTP and WebSocket transport with per-IP rate limiting.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};

use crate::silent::{Deadlines, Guard};
use crate::{Backend, codes, handle_body_from, handle_request_from};

/// Server settings (policy).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcConfig {
    /// Listen address.
    pub listen: SocketAddr,
    /// Burst allowed per client IP.
    pub burst: u32,
    /// Sustained requests per second per client IP.
    pub per_second: u32,
    /// Largest request body in bytes (a 2 MB block in hex plus framing).
    pub max_body: usize,
    /// Bearer token of the admin methods; `None` disables them.
    pub admin_token: Option<String>,
}

impl RpcConfig {
    /// Defaults: 200-request burst, 50 per second, 5 MB bodies.
    #[must_use]
    pub const fn new(listen: SocketAddr) -> RpcConfig {
        RpcConfig { listen, burst: 200, per_second: 50, max_body: 5_000_000, admin_token: None }
    }
}

/// Token bucket per client IP.
#[derive(Debug)]
pub struct RateLimiter {
    burst: u32,
    per_second: u32,
    buckets: Mutex<BTreeMap<IpAddr, (NanoTokens, Instant)>>,
}

/// Tokens in billionths, so the limiter needs no floating point and loses nothing: one nanosecond at `r` tokens a second is `r` billionths.
/// A coarser unit drops what is left of every interval: counted in whole milliseconds, a client calling every half millisecond never earned a
/// token back.
type NanoTokens = u64;

/// One token.
const TOKEN: NanoTokens = 1_000_000_000;

impl RateLimiter {
    /// A limiter.
    #[must_use]
    pub fn new(burst: u32, per_second: u32) -> RateLimiter {
        RateLimiter { burst, per_second, buckets: Mutex::new(BTreeMap::new()) }
    }

    /// Takes one token for `ip`; false when the client is over its rate.
    pub fn allow(&self, ip: IpAddr, now: Instant) -> bool {
        self.allow_many(ip, 1, now)
    }

    /// Takes `count` tokens for `ip`, all or none, for a request that costs more than one.
    pub fn allow_many(&self, ip: IpAddr, count: u32, now: Instant) -> bool {
        let ip = crate::connections::client_group(ip);
        let cap = u64::from(self.burst) * TOKEN;
        let Ok(mut buckets) = self.buckets.lock() else { return false };
        if buckets.len() > 100_000 {
            buckets.clear();
        }
        let (tokens, last) = buckets.entry(ip).or_insert((cap, now));
        let elapsed_ns = u64::try_from(now.saturating_duration_since(*last).as_nanos()).unwrap_or(u64::MAX);
        *tokens = tokens.saturating_add(elapsed_ns.saturating_mul(u64::from(self.per_second))).min(cap);
        // A caller reads the clock before it takes the lock, so `now` can be older than `last`. The clock of a bucket never goes back: the
        // time between the two would be credited a second time.
        *last = (*last).max(now);
        let cost = u64::from(count) * TOKEN;
        if *tokens >= cost {
            *tokens -= cost;
            true
        } else {
            false
        }
    }
}

struct AppState {
    backend: Arc<dyn Backend>,
    limiter: RateLimiter,
    admin_token: Option<String>,
    max_message: usize,
    ping_every: Duration,
}

/// Constant-time comparison of the `Authorization: Bearer` header with the admin token.
fn bearer_matches(headers: &axum::http::HeaderMap, token: &str) -> bool {
    let Some(given) =
        headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "))
    else {
        return false;
    };
    let (a, b) = (given.as_bytes(), token.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn limited() -> Response {
    let body =
        json!({ "jsonrpc": "2.0", "id": null, "error": { "code": codes::RATE_LIMITED, "message": "rate limited" } });
    (StatusCode::TOO_MANY_REQUESTS, [(header::CONTENT_TYPE, "application/json")], body.to_string()).into_response()
}

async fn http_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Response {
    if !state.limiter.allow(peer.ip(), Instant::now()) {
        return limited();
    }
    let backend = Arc::clone(&state.backend);
    let admin = state.admin_token.as_deref().is_some_and(|token| bearer_matches(&headers, token));
    let client = Some(peer.ip());
    let result = tokio::task::spawn_blocking(move || handle_body_from(backend.as_ref(), &body, admin, client)).await;
    match result {
        Ok(Some(v)) => ([(header::CONTENT_TYPE, "application/json")], v.to_string()).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn ws_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> Response {
    if !state.limiter.allow(peer.ip(), Instant::now()) {
        return limited();
    }
    // A message is capped like an HTTP body: the library default is 64 MiB, which a JSON array decodes to gigabytes of values (review 2026-12-19, H5).
    let max = state.max_message;
    ws.max_message_size(max).max_frame_size(max).on_upgrade(move |socket| ws_session(socket, state, peer.ip()))
}

async fn ws_session(socket: WebSocket, state: Arc<AppState>, ip: IpAddr) {
    let (mut tx, mut rx) = socket.split();
    let mut tips: Option<tokio::sync::broadcast::Receiver<crate::TipEvent>> = None;
    let mut subscription = 0u64;
    // A subscriber only listens: the pings make a live one answer, so that a mute one is told apart and closed (see `silent`).
    // No ping before `ping_every` has passed: the first tick of `interval` is immediate and the ping would come before the first answer.
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + state.ping_every, state.ping_every);
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
            msg = rx.next() => {
                let text = match msg {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break,
                };
                if !state.limiter.allow(ip, Instant::now()) {
                    let _ = tx.send(Message::Text(json!({"jsonrpc":"2.0","id":null,"error":{"code":codes::RATE_LIMITED,"message":"rate limited"}}).to_string().into())).await;
                    continue;
                }
                let Ok(request) = serde_json::from_str::<Value>(text.as_str()) else { break };
                let reply = if request.get("method").and_then(Value::as_str) == Some("subscribe_tips") {
                    subscription += 1;
                    tips = Some(state.backend.subscribe_tips());
                    request.get("id").cloned().map(|id| json!({"jsonrpc":"2.0","id":id,"result":subscription}))
                } else {
                    let backend = Arc::clone(&state.backend);
                    tokio::task::spawn_blocking(move || handle_request_from(backend.as_ref(), &request, false, Some(ip)))
                        .await
                        .ok()
                        .flatten()
                };
                if let Some(r) = reply && tx.send(Message::Text(r.to_string().into())).await.is_err() {
                    break;
                }
            }
            tip = async { match tips.as_mut() { Some(r) => r.recv().await.ok(), None => std::future::pending().await } } => {
                if let Some(t) = tip {
                    let note = json!({"jsonrpc":"2.0","method":"tip","params":{"subscription":subscription,"result":{"height":t.height,"hash":hex::encode(t.hash)}}});
                    if tx.send(Message::Text(note.to_string().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
}

/// The router (exposed for tests).
pub fn router(backend: Arc<dyn Backend>, config: &RpcConfig) -> Router {
    router_pinged(backend, config, Deadlines::default().ping_every)
}

/// [`router`] with a given interval of the WebSocket pings (tests take a short one).
pub(crate) fn router_pinged(backend: Arc<dyn Backend>, config: &RpcConfig, ping_every: Duration) -> Router {
    let state = Arc::new(AppState {
        backend,
        limiter: RateLimiter::new(config.burst, config.per_second),
        admin_token: config.admin_token.clone(),
        max_message: config.max_body,
        ping_every,
    });
    Router::new()
        .route("/", post(http_handler))
        .route("/ws", get(ws_handler))
        .layer(axum::extract::DefaultBodyLimit::max(config.max_body))
        .with_state(state)
}

/// Serves until the task is dropped.
pub async fn serve(backend: Arc<dyn Backend>, config: RpcConfig) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    tracing::info!(addr = %config.listen, "JSON-RPC listening");
    Guard::default().serve_http(listener, router(backend, &config)).await
}
