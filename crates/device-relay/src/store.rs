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
    /// Mailboxes the memory store holds at once (review 2026-12-19, F2). Valkey is bounded by its `maxmemory` with `noeviction`.
    pub mailboxes: usize,
    /// Different mailboxes one session may write to: a phone writes to its few rigs, not to thousands of ids.
    pub recipients_per_session: usize,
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
            mailboxes: 200_000,
            recipients_per_session: 16,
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
    /// The relay holds the most mailboxes it takes.
    Busy,
    /// The backend failed.
    Backend(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Full => f.write_str("mailbox full"),
            StoreError::Busy => f.write_str("relay full"),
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

/// Valkey keeps a mailbox as a list; each message is stored as 13 decimal digits (its arrival, milliseconds since the epoch) followed by the
/// ciphertext, so that its age is its own and not the mailbox's (review 2026-12-19, F7: the expiry of the list was reset by every push, and an old
/// message lived as long as the mailbox was written to).
const STAMP_LEN: usize = 13;

/// Drops the expired messages at the head, then pushes, in one step: the cap is checked and the push done with no other client in between.
/// Returns 1 when pushed, 0 when the mailbox is full. `KEYS[1]` the mailbox; `ARGV`: cap, ttl in seconds, now in milliseconds, message.
const PUSH_SCRIPT: &str = r"
local ttl_ms = tonumber(ARGV[2]) * 1000
local now = tonumber(ARGV[3])
while true do
  local head = redis.call('LINDEX', KEYS[1], 0)
  if not head then break end
  local stamp = tonumber(string.sub(head, 1, 13))
  if stamp and now - stamp > ttl_ms then redis.call('LPOP', KEYS[1]) else break end
end
if redis.call('LLEN', KEYS[1]) >= tonumber(ARGV[1]) then return 0 end
redis.call('RPUSH', KEYS[1], ARGV[4])
redis.call('EXPIRE', KEYS[1], ARGV[2])
return 1
";

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

fn stamped(message: &[u8]) -> Vec<u8> {
    let mut out = format!("{:013}", now_ms()).into_bytes();
    out.extend_from_slice(message);
    out
}

/// The message and whether it is still within its time to live; a stored value with no stamp is returned as it is.
fn unstamp(stored: Vec<u8>, ttl: Duration) -> (Vec<u8>, bool) {
    let stamp = stored.get(..STAMP_LEN).and_then(|s| std::str::from_utf8(s).ok()).and_then(|s| s.parse::<u64>().ok());
    match stamp {
        Some(t) => {
            let live = u128::from(now_ms().saturating_sub(t)) <= ttl.as_millis();
            (stored[STAMP_LEN..].to_vec(), live)
        }
        None => (stored, true),
    }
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
                if !boxes.contains_key(to) && boxes.len() >= limits.mailboxes {
                    // Mailboxes whose messages all expired are not counted: forget them before refusing.
                    let now = Instant::now();
                    boxes.retain(|_, q| {
                        q.back().is_some_and(|(t, _)| now.saturating_duration_since(*t) <= limits.message_ttl)
                    });
                    if boxes.len() >= limits.mailboxes {
                        return Err(StoreError::Busy);
                    }
                }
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
                let pushed: i64 = redis::cmd("EVAL")
                    .arg(PUSH_SCRIPT)
                    .arg(1)
                    .arg(mb_key(to))
                    .arg(limits.mailbox_messages)
                    .arg(secs(limits.message_ttl))
                    .arg(now_ms())
                    .arg(stamped(&message))
                    .query_async(&mut c)
                    .await?;
                if pushed == 1 { Ok(()) } else { Err(StoreError::Full) }
            }
        }
    }

    /// Puts an undelivered message back at the head of its mailbox.
    ///
    /// # Errors
    /// When the backend fails.
    pub async fn unpop(&self, id: &MailboxId, message: Vec<u8>, limits: &RelayLimits) -> Result<(), StoreError> {
        match self {
            Store::Memory(m) => {
                m.mailboxes.lock().map_err(poisoned)?.entry(*id).or_default().push_front((Instant::now(), message));
                Ok(())
            }
            Store::Valkey(c) => {
                // A mailbox emptied by the pop no longer exists, and a push to a missing key gives it no expiry: without this the message
                // stayed for ever (review 2026-12-19, F7).
                let key = mb_key(id);
                let _: () = redis::pipe()
                    .lpush(&key, stamped(&message))
                    .expire(&key, secs(limits.message_ttl))
                    .query_async(&mut c.clone())
                    .await?;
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
                let mut found = None;
                while let Some((t, msg)) = q.pop_front() {
                    if now.saturating_duration_since(t) <= limits.message_ttl {
                        found = Some(msg);
                        break;
                    }
                }
                // An emptied mailbox is forgotten, so that the cap counts mailboxes that hold something.
                if q.is_empty() {
                    boxes.remove(id);
                }
                Ok(found)
            }
            Store::Valkey(c) => {
                let mut c = c.clone();
                loop {
                    let stored: Option<Vec<u8>> = c.lpop(mb_key(id), None).await?;
                    let Some(stored) = stored else { return Ok(None) };
                    let (message, live) = unstamp(stored, limits.message_ttl);
                    if live {
                        return Ok(Some(message));
                    }
                }
            }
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
