//! The hub's protocol, seen from the volunteer: a few JSON messages with a fixed shape, each signed with the key the hub gave at
//! registration (a key of this exchange only, never a wallet key), over HTTPS with certificate checking. The server sends data and
//! numbers, never code; anything that does not fit the shape or the bounds is refused.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::unit::{self, Commitment, MAX_DATA_BYTES, Trained, Unit};

/// Largest JSON reply read.
const MAX_REPLY: u64 = 256 * 1024;
/// Most candidates the hub may ask to open.
const MAX_CHALLENGE: usize = 64;

/// Why an exchange with the hub did not give what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubError {
    /// No answer (name, network, certificate).
    Unreachable(String),
    /// The hub asks volunteers to wait (its host is busy).
    Suspended(String),
    /// The hub does not know this identity any more (it restarted).
    UnknownIdentity,
    /// The hub said no: its code (`round_done`, `banned`, `nothing_to_compute`, ...).
    Refused(String),
    /// The answer does not fit the protocol or the bounds of this program.
    Invalid(String),
}

impl std::fmt::Display for HubError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HubError::Unreachable(e) => write!(f, "the science server cannot be reached: {e}"),
            HubError::Suspended(e) => write!(f, "the science server asks volunteers to wait: {e}"),
            HubError::UnknownIdentity => f.write_str("the science server no longer knows this identity"),
            HubError::Refused(e) => write!(f, "the science server refused: {e}"),
            HubError::Invalid(e) => write!(f, "the science server sent something this program does not accept: {e}"),
        }
    }
}

/// An identity on one hub: the hub's identifier and the key that signs the messages of this exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// Identifier, 64 hex characters.
    pub miner: String,
    /// Message key, 64 hex characters.
    pub key: String,
    /// The pseudonym the hub shows in its statistics, when it gives one.
    #[serde(default)]
    pub public_id: Option<String>,
}

impl Identity {
    /// The 32 bytes of the identifier.
    ///
    /// # Errors
    /// Not 64 hex characters.
    pub fn miner_bytes(&self) -> Result<[u8; 32], HubError> {
        hex32(&self.miner)
    }
}

/// A unit as the hub sends it, checked for shape; the unit is still checked against its data before it is computed.
#[derive(Debug, Clone)]
pub struct Task {
    /// Task name.
    pub name: String,
    /// Scientific domain, in the hub's words.
    pub domain: String,
    /// What the task is for, in the hub's words.
    pub purpose: String,
    /// SHA-256 of the records file.
    pub data: [u8; 32],
    /// Size of the records file, when told.
    pub bytes: Option<u64>,
    /// The unit.
    pub unit: Unit,
}

#[derive(Deserialize)]
struct WireTask {
    kind: Option<String>,
    task: String,
    data: String,
    unit_no: u64,
    count: u32,
    steps: u32,
    batch: u32,
    hidden: usize,
    weights: Vec<i32>,
    domain: Option<String>,
    #[serde(rename = "use")]
    purpose: Option<String>,
    bytes: Option<u64>,
}

/// What the hub recorded for one identity (its own measure, since it last started).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HubCount {
    /// Units judged.
    pub units: u64,
    /// Units accepted.
    pub accepted: u64,
    /// Times this identity's model became the task's model.
    pub champions: u64,
    /// Error taken off by those models, in millionths of the task's baseline.
    pub gain_ppm: i64,
}

/// The hub's history of one identity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HubHistory {
    /// Units judged.
    pub units: u64,
    /// Units accepted.
    pub accepted: u64,
    /// Units not accepted, stale ones included.
    pub refused: u64,
    /// Champion moves.
    pub champions: u64,
    /// Per task.
    pub tasks: BTreeMap<String, HubCount>,
    /// The pseudonym the hub shows.
    pub public_id: Option<String>,
}

/// What the hub publishes about all its volunteers together. An identity costs nothing: the figures count pseudonyms, not people.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Collective {
    /// First registration, Unix seconds.
    pub since: Option<u64>,
    /// Identities seen.
    pub identities: u64,
    /// Identities seen in the last ten minutes.
    pub active: u64,
    /// Units returned.
    pub returned: u64,
    /// Units validated.
    pub validated: u64,
}

#[derive(Deserialize)]
struct WireStats {
    since: Option<u64>,
    workers: WireWorkers,
    tasks: WireUnits,
}

#[derive(Deserialize)]
struct WireWorkers {
    seen_total: u64,
    active_last_10_min: u64,
}

#[derive(Deserialize)]
struct WireUnits {
    returned: u64,
    validated: u64,
}

/// A server text shown to the user: control characters removed, bounded.
#[must_use]
pub fn clean(text: &str, most: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(most).collect()
}

/// A short code or name from the server: letters, digits, dash, underscore.
fn word(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= 40 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
        .then(|| text.to_owned())
}

fn hex32(text: &str) -> Result<[u8; 32], HubError> {
    let mut out = [0u8; 32];
    hex::decode_to_slice(text, &mut out).map_err(|_| HubError::Invalid("expected 32 bytes in hex".into()))?;
    Ok(out)
}

/// The address of a hub as this program accepts it: `https` to any host, plain `http` to this computer only, no user name, query
/// or fragment. Returns it without a trailing slash.
///
/// # Errors
/// Any other address.
pub fn check_url(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err("the science server address must start with https://".into());
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty()
        || url.len() > 200
        || url.chars().any(|c| c.is_whitespace() || c.is_control() || "@?#\\".contains(c))
    {
        return Err("this is not a science server address".into());
    }
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if !secure && !["127.0.0.1", "localhost", "[::1]"].contains(&host) {
        return Err("plain http is accepted to this computer only: use https".into());
    }
    Ok(url.to_owned())
}

/// The connection to one hub.
pub struct Hub {
    agent: ureq::Agent,
    base: String,
    /// Bytes of message and file bodies sent and received.
    bytes: AtomicU64,
}

impl Hub {
    /// A connection to `url`, trusting the operating system's certificates and, if given, those of `ca` (a PEM file, for a hub
    /// that signs its own certificate).
    ///
    /// # Errors
    /// An address this program does not accept, or an unreadable certificate file.
    pub fn new(url: &str, ca: Option<&Path>) -> Result<Hub, String> {
        let base = check_url(url)?;
        let mut roots: Vec<ureq::tls::Certificate<'static>> = rustls_native_certs::load_native_certs()
            .certs
            .iter()
            .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
            .collect();
        if let Some(path) = ca {
            let pem = std::fs::read(path).map_err(|e| format!("certificate file: {e}"))?;
            roots.push(ureq::tls::Certificate::from_pem(&pem).map_err(|e| format!("certificate file: {e}"))?);
        }
        let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::new_with_certs(&roots)).build();
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .max_redirects(0)
            .tls_config(tls)
            .build()
            .into();
        Ok(Hub { agent, base, bytes: AtomicU64::new(0) })
    }

    /// The bytes sent and received since the last call.
    pub fn take_bytes(&self) -> u64 {
        self.bytes.swap(0, Ordering::Relaxed)
    }

    fn count(&self, n: usize) {
        self.bytes.fetch_add(n as u64, Ordering::Relaxed);
    }

    fn post(&self, path: &str, identity: Option<&Identity>, message: &Value) -> Result<Value, HubError> {
        let body = serde_json::to_vec(message).map_err(|e| HubError::Invalid(e.to_string()))?;
        let mut request = self.agent.post(format!("{}{path}", self.base)).header("Content-Type", "application/json");
        if let Some(id) = identity {
            let key = hex32(&id.key)?;
            let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&key).map_err(|e| HubError::Invalid(e.to_string()))?;
            mac.update(path.as_bytes());
            mac.update(b"\n");
            mac.update(&body);
            request = request.header("X-Miner", &id.miner).header("X-Mac", hex::encode(mac.finalize().into_bytes()));
        }
        self.count(body.len());
        let mut reply = request.send(&body[..]).map_err(|e| HubError::Unreachable(e.to_string()))?;
        let status = reply.status().as_u16();
        let raw = reply
            .body_mut()
            .with_config()
            .limit(MAX_REPLY)
            .read_to_vec()
            .map_err(|e| HubError::Unreachable(e.to_string()))?;
        self.count(raw.len());
        let value: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
        let code = value.get("error").and_then(Value::as_str).and_then(word);
        match (status, code.as_deref()) {
            (200, _) if value.is_object() => Ok(value),
            (503, _) => Err(HubError::Suspended(
                value.get("reason").and_then(Value::as_str).map_or_else(|| "busy".into(), |r| clean(r, 120)),
            )),
            (403, Some("bad_mac")) => Err(HubError::UnknownIdentity),
            (409, Some(code)) => Err(HubError::Refused(code.to_owned())),
            (_, code) => Err(HubError::Invalid(format!("status {status} {}", code.unwrap_or("")))),
        }
    }

    /// Registers an identity for a machine that computes on the processor (`gpu` false) or the graphics card, with the limit on
    /// the candidates of a unit and the records files it already holds.
    ///
    /// # Errors
    /// See [`HubError`].
    pub fn register(
        &self,
        gpu: bool,
        threads: usize,
        max_candidates: u32,
        have: &[String],
    ) -> Result<Identity, HubError> {
        let have: Vec<&String> = have.iter().take(64).collect();
        let message = json!({ "hardware": { "gpu": gpu, "threads": threads.clamp(1, 1024), "max_candidates": max_candidates, "have": have } });
        let reply = self.post("/register", None, &message)?;
        let text =
            |name: &str| reply.get(name).and_then(Value::as_str).ok_or_else(|| HubError::Invalid(format!("no {name}")));
        let (miner, key) = (text("miner")?, text("key")?);
        hex32(miner)?;
        hex32(key)?;
        Ok(Identity {
            miner: miner.into(),
            key: key.into(),
            public_id: reply.get("public_id").and_then(Value::as_str).and_then(word),
        })
    }

    /// Asks for a unit. The only kind of job accepted is a training unit.
    ///
    /// # Errors
    /// See [`HubError`].
    pub fn task(&self, identity: &Identity) -> Result<Task, HubError> {
        let reply = self.post("/task", Some(identity), &json!({}))?;
        let wire: WireTask = serde_json::from_value(reply).map_err(|e| HubError::Invalid(e.to_string()))?;
        if let Some(kind) = wire.kind {
            return Err(HubError::Invalid(format!("unknown kind of job: {}", clean(&kind, 40))));
        }
        Ok(Task {
            name: word(&wire.task).ok_or_else(|| HubError::Invalid("task name".into()))?,
            domain: wire.domain.map_or_else(|| "Not stated".into(), |d| clean(&d, 60)),
            purpose: wire.purpose.map_or_else(|| "Not described by the server".into(), |d| clean(&d, 240)),
            data: hex32(&wire.data)?,
            bytes: wire.bytes,
            unit: Unit {
                unit_no: wire.unit_no,
                count: wire.count,
                steps: wire.steps,
                batch: wire.batch,
                hidden: wire.hidden,
                weights: wire.weights,
            },
        })
    }

    /// The records file of hash `sha256`, at most `most` bytes. The caller checks the hash.
    ///
    /// # Errors
    /// See [`HubError`].
    pub fn data(&self, sha256: &[u8; 32], most: usize) -> Result<Vec<u8>, HubError> {
        let url = format!("{}/data/{}", self.base, hex::encode(sha256));
        let mut reply = self.agent.get(url).call().map_err(|e| HubError::Unreachable(e.to_string()))?;
        match reply.status().as_u16() {
            200 => {}
            503 => return Err(HubError::Suspended("busy".into())),
            status => return Err(HubError::Invalid(format!("no data file (status {status})"))),
        }
        let mut reader = reply.body_mut().with_config().limit(most.min(MAX_DATA_BYTES) as u64).reader();
        // Counted as it arrives: a download that fails half way has used the network all the same.
        let (mut raw, mut chunk) = (Vec::new(), [0; 16 * 1024]);
        loop {
            let n = reader.read(&mut chunk).map_err(|e| HubError::Invalid(format!("data file: {e}")))?;
            if n == 0 {
                return Ok(raw);
            }
            self.count(n);
            raw.extend_from_slice(&chunk[..n]);
        }
    }

    /// Sends the result of a unit and returns the candidates the hub asks to open.
    ///
    /// # Errors
    /// See [`HubError`].
    pub fn submit(&self, identity: &Identity, unit: &Unit, commitment: &Commitment) -> Result<Vec<u32>, HubError> {
        let Trained { hidden, ref weights, error } = commitment.winner;
        let message = json!({
            "champion": hex::encode(unit::model_id(unit.hidden, &unit.weights)),
            "root": hex::encode(commitment.root()),
            "best": commitment.best,
            "hidden": hidden,
            "weights": weights,
            "error": error,
        });
        let reply = self.post("/submit", Some(identity), &message)?;
        let asked: Vec<u32> = reply
            .get("challenge")
            .and_then(|c| serde_json::from_value(c.clone()).ok())
            .ok_or_else(|| HubError::Invalid("no challenge".into()))?;
        if asked.len() > MAX_CHALLENGE || asked.iter().any(|&j| j >= unit.count) {
            return Err(HubError::Invalid("challenge out of bounds".into()));
        }
        Ok(asked)
    }

    /// Opens the asked candidates and returns the hub's verdict on the unit.
    ///
    /// # Errors
    /// See [`HubError`].
    pub fn open(&self, identity: &Identity, commitment: &Commitment, asked: &[u32]) -> Result<String, HubError> {
        let openings: Vec<Value> = asked
            .iter()
            .filter_map(|&j| commitment.open(j))
            .map(|o| {
                let proof: Vec<Value> =
                    o.proof.iter().map(|(left, sibling)| json!([left, hex::encode(sibling)])).collect();
                json!({ "model": hex::encode(o.model), "error": o.error, "proof": proof })
            })
            .collect();
        let reply = self.post("/open", Some(identity), &json!({ "openings": openings }))?;
        reply
            .get("verdict")
            .and_then(Value::as_str)
            .and_then(word)
            .ok_or_else(|| HubError::Invalid("no verdict".into()))
    }

    /// The hub's public figures for all volunteers.
    ///
    /// # Errors
    /// See [`HubError`].
    pub fn collective(&self) -> Result<Collective, HubError> {
        let url = format!("{}/v1/public/stats", self.base);
        let mut reply = self.agent.get(url).call().map_err(|e| HubError::Unreachable(e.to_string()))?;
        if reply.status().as_u16() != 200 {
            return Err(HubError::Invalid(format!("no public figures (status {})", reply.status().as_u16())));
        }
        let raw = reply
            .body_mut()
            .with_config()
            .limit(MAX_REPLY)
            .read_to_vec()
            .map_err(|e| HubError::Invalid(format!("public figures: {e}")))?;
        self.count(raw.len());
        let wire: WireStats = serde_json::from_slice(&raw).map_err(|e| HubError::Invalid(e.to_string()))?;
        Ok(Collective {
            since: wire.since,
            identities: wire.workers.seen_total,
            active: wire.workers.active_last_10_min,
            returned: wire.tasks.returned,
            validated: wire.tasks.validated,
        })
    }

    /// What the hub recorded for this identity.
    ///
    /// # Errors
    /// See [`HubError`].
    pub fn history(&self, identity: &Identity) -> Result<HubHistory, HubError> {
        let reply = self.post("/history", Some(identity), &json!({}))?;
        let mut history: HubHistory = serde_json::from_value(reply).map_err(|e| HubError::Invalid(e.to_string()))?;
        history.tasks.retain(|name, _| word(name).is_some());
        while history.tasks.len() > 64 {
            history.tasks.pop_last();
        }
        history.public_id = history.public_id.as_deref().and_then(word);
        Ok(history)
    }
}
