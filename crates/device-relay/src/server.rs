//! The relay server: one authenticated WebSocket per device (ADR 0042).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures::StreamExt;
use swanomaly_crypto::ed25519::verify_strict;
use swanomaly_rpc::connections::ConnectionCap;
use swanomaly_rpc::proxy::TrustedProxies;
use swanomaly_rpc::server::RateLimiter;

use crate::store::{RelayLimits, Store, StoreError};
use crate::{Frame, MailboxId, auth_message, mailbox_of};

/// How often an open session looks for new messages.
const POLL: Duration = Duration::from_millis(200);
/// How long a device has to answer the challenge.
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);

/// Shared relay state.
pub struct Relay {
    /// Mailboxes and watches.
    pub store: Store,
    /// Limits.
    pub limits: RelayLimits,
    /// New connections per IP.
    pub connections: RateLimiter,
    /// Frames per second allowed on one connection (burst, rate).
    pub frame_rate: (u32, u32),
    /// Reverse proxies whose `X-Forwarded-For` is believed (review finding A-1); none by default, so the socket peer is the client.
    pub proxies: TrustedProxies,
    /// Open sessions, in total and per client (review finding A-5).
    pub sessions: Arc<ConnectionCap>,
    /// A session that sends nothing and receives nothing for this long is closed (review 2026-12-19, F2).
    pub idle_timeout: Duration,
    /// The name clients know this relay by (see [`crate::relay_id`]), which they sign into their authentication (review 2026-12-19, F5). Empty:
    /// no device can authenticate.
    pub public_host: String,
}

/// Open sessions the relay accepts in total, and from one client address.
pub const MAX_SESSIONS: usize = 5_000;
/// See [`MAX_SESSIONS`]: a phone and a rig, a few devices of one household.
pub const MAX_SESSIONS_PER_IP: usize = 20;

impl Relay {
    /// A relay with default limits: 10 connections then 1 per second per IP, 20 frames then 5
    /// per second per connection.
    #[must_use]
    pub fn new(store: Store) -> Relay {
        Relay {
            store,
            limits: RelayLimits::default(),
            connections: RateLimiter::new(10, 1),
            frame_rate: (20, 5),
            proxies: TrustedProxies::none(),
            sessions: ConnectionCap::new(MAX_SESSIONS, MAX_SESSIONS_PER_IP),
            idle_timeout: Duration::from_mins(15),
            public_host: String::new(),
        }
    }
}

/// The relay routes.
pub fn router(relay: Arc<Relay>) -> Router {
    Router::new().route("/v1/relay", get(upgrade)).route("/healthz", get(|| async { "ok" })).with_state(relay)
}

async fn upgrade(
    State(relay): State<Arc<Relay>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: axum::http::HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    // Behind the reverse proxy the peer is the proxy: the client is in X-Forwarded-For, believed only from a trusted peer.
    let client = relay.proxies.client_ip_http(peer.ip(), &headers);
    if !relay.connections.allow(client, Instant::now()) {
        return (StatusCode::TOO_MANY_REQUESTS, "slow down").into_response();
    }
    let Some(permit) = relay.sessions.try_open(client) else {
        return (StatusCode::SERVICE_UNAVAILABLE, "too many open sessions").into_response();
    };
    let max = relay.limits.message_bytes + 16;
    ws.max_message_size(max + 1024).max_frame_size(max + 1024).on_upgrade(move |socket| async move {
        if let Err(e) = session(&relay, socket).await {
            tracing::debug!("relay session ended: {e}");
        }
        drop(permit);
    })
}

fn text(frame: &Frame) -> Message {
    Message::Text(Utf8Bytes::from(serde_json::to_string(frame).unwrap_or_default()))
}

async fn authenticate(socket: &mut WebSocket, relay_name: &str) -> anyhow::Result<MailboxId> {
    let mut challenge = [0u8; 32];
    rand::RngExt::fill(&mut rand::rng(), &mut challenge);
    socket.send(text(&Frame::Challenge(hex::encode(challenge)))).await?;
    let reply = tokio::time::timeout(AUTH_TIMEOUT, socket.next()).await?.ok_or_else(|| anyhow::anyhow!("closed"))??;
    let Message::Text(t) = reply else { anyhow::bail!("expected the auth frame") };
    let Frame::Auth { key, sig } = serde_json::from_str(&t)? else { anyhow::bail!("expected the auth frame") };
    let key: [u8; 32] = hex::decode(key)?.try_into().map_err(|_| anyhow::anyhow!("key size"))?;
    let sig: [u8; 64] = hex::decode(sig)?.try_into().map_err(|_| anyhow::anyhow!("signature size"))?;
    if verify_strict(&key, &auth_message(relay_name, &challenge), &sig).is_err() {
        socket.send(text(&Frame::Error("bad signature".into()))).await?;
        anyhow::bail!("bad signature");
    }
    Ok(mailbox_of(&key))
}

async fn session(relay: &Relay, mut socket: WebSocket) -> anyhow::Result<()> {
    let me = authenticate(&mut socket, &relay.public_host).await?;
    socket.send(text(&Frame::Ready(hex::encode(me)))).await?;
    let frames = RateLimiter::new(relay.frame_rate.0, relay.frame_rate.1);
    let me_ip = std::net::IpAddr::from([0, 0, 0, 0]);
    let mut tick = tokio::time::interval(POLL);
    let mut last_activity = Instant::now();
    let mut recipients: std::collections::BTreeSet<MailboxId> = std::collections::BTreeSet::new();
    loop {
        tokio::select! {
            incoming = socket.next() => {
                let Some(msg) = incoming else { return Ok(()) };
                let msg = msg?;
                last_activity = Instant::now();
                if matches!(msg, Message::Close(_)) {
                    return Ok(());
                }
                if matches!(msg, Message::Ping(_) | Message::Pong(_)) {
                    continue;
                }
                if !frames.allow(me_ip, Instant::now()) {
                    socket.send(text(&Frame::Error("slow down".into()))).await?;
                    continue;
                }
                if let Some(answer) = handle(relay, &me, msg, &mut recipients).await {
                    socket.send(text(&answer)).await?;
                }
            }
            _ = tick.tick() => {
                if last_activity.elapsed() > relay.idle_timeout {
                    return Ok(());
                }
                while let Some(m) = relay.store.pop(&me, &relay.limits).await? {
                    last_activity = Instant::now();
                    if let Err(e) = socket.send(Message::Binary(m.clone().into())).await {
                        relay.store.unpop(&me, m, &relay.limits).await?;
                        return Err(e.into());
                    }
                }
            }
        }
    }
}

async fn handle(
    relay: &Relay,
    me: &MailboxId,
    msg: Message,
    recipients: &mut std::collections::BTreeSet<MailboxId>,
) -> Option<Frame> {
    match msg {
        Message::Binary(b) => {
            if b.len() <= 16 || b.len() > 16 + relay.limits.message_bytes {
                return Some(Frame::Error("message size".into()));
            }
            let mut to = [0u8; 16];
            to.copy_from_slice(&b[..16]);
            if !recipients.contains(&to) && recipients.len() >= relay.limits.recipients_per_session {
                return Some(Frame::Error("too many recipients".into()));
            }
            match relay.store.push(&to, b[16..].to_vec(), &relay.limits).await {
                Ok(()) => {
                    recipients.insert(to);
                    None
                }
                Err(StoreError::Full) => Some(Frame::Error("mailbox full".into())),
                Err(StoreError::Busy) => Some(Frame::Error("relay full".into())),
                Err(e) => {
                    tracing::warn!("{e}");
                    Some(Frame::Error("try again".into()))
                }
            }
        }
        Message::Text(t) => match serde_json::from_str::<Frame>(&t) {
            Ok(Frame::Watch(w)) => {
                let valid = !w.token.is_empty()
                    && w.token.len() <= 512
                    && w.addresses.len() <= relay.limits.watch_addresses
                    && w.addresses
                        .iter()
                        .all(|a| a.len() <= 90 && a.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
                if !valid {
                    return Some(Frame::Error("invalid watch".into()));
                }
                Some(match relay.store.set_watch(me, Some(w), &relay.limits).await {
                    Ok(()) => Frame::Ok("watch".into()),
                    Err(_) => Frame::Error("try again".into()),
                })
            }
            Ok(Frame::Unwatch) => Some(match relay.store.set_watch(me, None, &relay.limits).await {
                Ok(()) => Frame::Ok("unwatch".into()),
                Err(_) => Frame::Error("try again".into()),
            }),
            _ => Some(Frame::Error("unknown frame".into())),
        },
        _ => None,
    }
}
