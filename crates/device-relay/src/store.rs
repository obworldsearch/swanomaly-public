//! Mailboxes and watches (ADR 0042): Valkey in production (§18.3), memory for tests and a single
//! instance. The relay stores only ciphertext, push tokens and the addresses they watch.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use redis::AsyncCommands;
use serde::{Deserialize, Serialize};

use crate::MailboxId;

/// Operational limits (policy, not protocol constants).
#[derive(Debug, Clone, Copy)]
pub struct RelayLimits {
    /// Waiting messages per mailbox.
    pub mailbox_messages: usize,
    /// Bytes per message.
    pub message_bytes: usize,
    /// How long an undelivered message is kept.
    pub message_ttl: Duration,
    /// Addresses per watch.
    pub watch_addresses: usize,
    /// How long a watch lives without renewal.
    pub watch_ttl: Duration,
}

impl Default for RelayLimits {
    fn default() -> RelayLimits {
        RelayLimits {
            mailbox_messages: 256,
            message_bytes: 8 * 1024,
            message_ttl: Duration::from_hours(24),
            watch_addresses: 20,
            watch_ttl: Duration::from_hours(30 * 24),
        }
    }
}

/// Push platform of a watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// Apple Push Notification service.
    Apns,
    /// Firebase Cloud Messaging.
    Fcm,
}

/// A phone's watched addresses and where to push.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    /// Push platform.
    pub platform: Platform,
    /// Device push token.
    pub token: String,
    /// Watched addresses (Bech32m text).
    pub addresses: Vec<String>,
}

/// Store errors.
#[derive(Debug)]
pub enum StoreError {
    /// The recipient's mailbox holds the maximum number of messages.
    Full,
    /// The backend failed.
    Backend(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Full => f.write_str("mailbox full"),
            StoreError::Backend(e) => write!(f, "store: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<redis::RedisError> for StoreError {
    fn from(e: redis::RedisError) -> StoreError {
        StoreError::Backend(e.to_string())
    }
}

/// Mailbox and watch storage.
pub enum Store {
    /// In-process (tests, one relay instance).
    Memory(MemoryStore),
    /// Valkey (production, several relay instances).
    Valkey(redis::aio::MultiplexedConnection),
}

/// Messages waiting in one mailbox, with their arrival time.
type Queue = VecDeque<(Instant, Vec<u8>)>;

/// In-memory store.
#[derive(Default)]
pub struct MemoryStore {
    mailboxes: Mutex<BTreeMap<MailboxId, Queue>>,
    watches: Mutex<BTreeMap<MailboxId, (Instant, Watch)>>,
}

fn mb_key(id: &MailboxId) -> String {
    format!("relay:mb:{}", hex::encode(id))
}
fn watch_key(id: &MailboxId) -> String {
    format!("relay:w:{}", hex::encode(id))
}
fn addr_key(address: &str) -> String {
    format!("relay:a:{address}")
}

fn secs(d: Duration) -> i64 {
    i64::try_from(d.as_secs()).unwrap_or(i64::MAX)
}

fn poisoned<T>(_: T) -> StoreError {
    StoreError::Backend("lock poisoned".into())
}

impl Store {
    /// A memory store.
    #[must_use]
    pub fn memory() -> Store {
        Store::Memory(MemoryStore::default())
    }

    /// A Valkey store at `url` (redis://host:port).
    ///
    /// # Errors
    /// When the server cannot be reached.
    pub async fn valkey(url: &str) -> Result<Store, StoreError> {
        let client = redis::Client::open(url)?;
        Ok(Store::Valkey(client.get_multiplexed_async_connection().await?))
    }

    /// Appends a message to a mailbox.
    ///
    /// # Errors
    /// [`StoreError::Full`] when the mailbox holds `limits.mailbox_messages` messages.
    pub async fn push(&self, to: &MailboxId, message: Vec<u8>, limits: &RelayLimits) -> Result<(), StoreError> {
        match self {
            Store::Memory(m) => {
                let mut boxes = m.mailboxes.lock().map_err(poisoned)?;
                let q = boxes.entry(*to).or_default();
                let now = Instant::now();
                while q.front().is_some_and(|(t, _)| now.saturating_duration_since(*t) > limits.message_ttl) {
                    q.pop_front();
                }
                if q.len() >= limits.mailbox_messages {
                    return Err(StoreError::Full);
                }
                q.push_back((now, message));
                Ok(())
            }
            Store::Valkey(c) => {
                let mut c = c.clone();
                let key = mb_key(to);
                let len: usize = c.llen(&key).await?;
                if len >= limits.mailbox_messages {
                    return Err(StoreError::Full);
                }
                let _: () = redis::pipe()
                    .rpush(&key, message)
                    .expire(&key, secs(limits.message_ttl))
                    .query_async(&mut c)
                    .await?;
                Ok(())
            }
        }
    }

    /// Puts an undelivered message back at the head of its mailbox.
    ///
    /// # Errors
    /// When the backend fails.
    pub async fn unpop(&self, id: &MailboxId, message: Vec<u8>) -> Result<(), StoreError> {
        match self {
            Store::Memory(m) => {
                m.mailboxes.lock().map_err(poisoned)?.entry(*id).or_default().push_front((Instant::now(), message));
                Ok(())
            }
            Store::Valkey(c) => {
                let _: () = c.clone().lpush(mb_key(id), message).await?;
                Ok(())
            }
        }
    }

    /// Takes the oldest message of a mailbox, if any.
    ///
    /// # Errors
    /// When the backend fails.
    pub async fn pop(&self, id: &MailboxId, limits: &RelayLimits) -> Result<Option<Vec<u8>>, StoreError> {
        match self {
            Store::Memory(m) => {
                let mut boxes = m.mailboxes.lock().map_err(poisoned)?;
                let Some(q) = boxes.get_mut(id) else { return Ok(None) };
                let now = Instant::now();
                while let Some((t, msg)) = q.pop_front() {
                    if now.saturating_duration_since(t) <= limits.message_ttl {
                        return Ok(Some(msg));
                    }
                }
                boxes.remove(id);
                Ok(None)
            }
            Store::Valkey(c) => Ok(c.clone().lpop(mb_key(id), None).await?),
        }
    }

    /// Replaces the watch of a mailbox (`None` removes it).
    ///
    /// # Errors
    /// When the backend fails.
    pub async fn set_watch(
        &self,
        id: &MailboxId,
        watch: Option<Watch>,
        limits: &RelayLimits,
    ) -> Result<(), StoreError> {
        match self {
            Store::Memory(m) => {
                let mut w = m.watches.lock().map_err(poisoned)?;
                match watch {
                    Some(watch) => w.insert(*id, (Instant::now(), watch)),
                    None => w.remove(id),
                };
                Ok(())
            }
            Store::Valkey(c) => {
                let mut c = c.clone();
                let key = watch_key(id);
                let member = hex::encode(id);
                let old: Option<String> = c.get(&key).await?;
                let mut pipe = redis::pipe();
                if let Some(old) = old.and_then(|o| serde_json::from_str::<Watch>(&o).ok()) {
                    for a in &old.addresses {
                        pipe.srem(addr_key(a), &member);
                    }
                }
                match watch {
                    Some(watch) => {
                        let json = serde_json::to_string(&watch).map_err(|e| StoreError::Backend(e.to_string()))?;
                        pipe.set_ex(&key, json, limits.watch_ttl.as_secs());
                        for a in &watch.addresses {
                            pipe.sadd(addr_key(a), &member).expire(addr_key(a), secs(limits.watch_ttl));
                        }
                    }
                    None => {
                        pipe.del(&key);
                    }
                }
                let _: () = pipe.query_async(&mut c).await?;
                Ok(())
            }
        }
    }

    /// The live watches that include `address`.
    ///
    /// # Errors
    /// When the backend fails.
    pub async fn watchers_of(&self, address: &str, limits: &RelayLimits) -> Result<Vec<Watch>, StoreError> {
        match self {
            Store::Memory(m) => {
                let now = Instant::now();
                let mut w = m.watches.lock().map_err(poisoned)?;
                w.retain(|_, (t, _)| now.saturating_duration_since(*t) <= limits.watch_ttl);
                Ok(w.values()
                    .filter(|(_, w)| w.addresses.iter().any(|a| a == address))
                    .map(|(_, w)| w.clone())
                    .collect())
            }
            Store::Valkey(c) => {
                let mut c = c.clone();
                let members: BTreeSet<String> = c.smembers(addr_key(address)).await?;
                let mut out = Vec::new();
                for m in members {
                    let json: Option<String> = c.get(format!("relay:w:{m}")).await?;
                    match json.and_then(|j| serde_json::from_str::<Watch>(&j).ok()) {
                        Some(w) if w.addresses.iter().any(|a| a == address) => out.push(w),
                        _ => {
                            let _: () = c.srem(addr_key(address), &m).await?;
                        }
                    }
                }
                Ok(out)
            }
        }
    }
}
