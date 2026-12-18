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

/// The message a device signs to open its mailbox.
#[must_use]
pub fn auth_message(challenge: &[u8; 32]) -> [u8; 32] {
    tagged_hash("swanomaly/v1/relay-auth", challenge)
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
