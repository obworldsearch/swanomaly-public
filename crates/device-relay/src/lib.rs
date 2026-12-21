//! Device relay (§17.4, §18.1, ADR 0042): mailboxes that carry Noise ciphertext between rigs and
//! phones, and push notifications for watched addresses.
//!
//! - [`server`]: the WebSocket relay (`/v1/relay`) over a [`store::Store`].
//! - [`pairing`]: the rig pairing protocol, without I/O.
//! - [`client`]: a Rust client for rigs (miner, desktop app) and the devnet check.
//! - [`watch`]: follows the public API and pushes "payment received" notifications.

pub mod client;
pub mod pairing;
pub mod server;
pub mod store;
pub mod watch;

use serde::{Deserialize, Serialize};
use swanomaly_primitives::hash::tagged_hash;

/// A mailbox id: the first 16 bytes of H("swanomaly/v1/relay-mailbox", Ed25519 public key).
pub type MailboxId = [u8; 16];

/// The mailbox of a relay key.
#[must_use]
pub fn mailbox_of(public_key: &[u8; 32]) -> MailboxId {
    let h = tagged_hash("swanomaly/v1/relay-mailbox", public_key);
    let mut id = [0u8; 16];
    id.copy_from_slice(&h[..16]);
    id
}

/// The name of a relay as its clients and the relay itself write it: the lowercase `host[:port]` of its URL, without the scheme, a path or the
/// default port of the scheme. `None` for a URL that is not `ws://` or `wss://` or has no host.
#[must_use]
pub fn relay_id(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let (default_port, rest) = if let Some(r) = lower.strip_prefix("wss://") {
        (":443", r)
    } else {
        (":80", lower.strip_prefix("ws://")?)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.strip_suffix(default_port).unwrap_or(authority);
    (!authority.is_empty() && !authority.contains('@')).then(|| authority.to_owned())
}

/// The message a device signs to open its mailbox on the relay named `relay` (see [`relay_id`]). The name is part of what is signed so that a
/// relay cannot pass another relay's challenge to a device and use the signature there (review 2026-12-19, F5); the tag says "v2" because the
/// message is not the one of the first version.
#[must_use]
pub fn auth_message(relay: &str, challenge: &[u8; 32]) -> [u8; 32] {
    let mut data = Vec::with_capacity(2 + relay.len() + 32);
    data.extend_from_slice(&u16::try_from(relay.len()).unwrap_or(u16::MAX).to_be_bytes());
    data.extend_from_slice(relay.as_bytes());
    data.extend_from_slice(challenge);
    tagged_hash("swanomaly/v2/relay-auth", &data)
}

/// Text frames of the relay protocol (JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frame {
    /// Server: sign this.
    Challenge(String),
    /// Client: its relay public key and the signature, hex.
    Auth {
        /// Ed25519 public key.
        key: String,
        /// Signature over [`auth_message`].
        sig: String,
    },
    /// Server: the mailbox is open.
    Ready(String),
    /// Client: replace this device's watch.
    Watch(store::Watch),
    /// Client: remove this device's watch.
    Unwatch,
    /// Server: the last request succeeded.
    Ok(String),
    /// Server: the last request failed.
    Error(String),
}

#[cfg(test)]
mod tests;
