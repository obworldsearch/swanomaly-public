//! What scientific computing keeps in the application's data folder: the user's choices, the history of contributions, the hub
//! identities and the data files. Nothing is written until the user saves a choice.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::hub::{Collective, HubHistory, Identity};
use crate::unit::Records;

/// The consent text the user accepts; a change of its meaning raises [`CONSENT_VERSION`].
pub const CONSENT_TEXT: &str = "Scientific computing is voluntary. It is not mining: it earns no coins and no reward, and it does not \
change your blocks. When it is on, this computer downloads bounded data files and small model descriptions from the science server, \
trains candidate models, and sends the results back under a random identifier. No wallet, key, recovery phrase or address is sent; \
like any server you connect to, the science server sees your network address. It uses processor time, graphics card time, \
electricity and network data within the limits you set. It makes no discovery by itself, and more volunteers improve the current \
models very little.";
/// Version of [`CONSENT_TEXT`].
pub const CONSENT_VERSION: u32 = 1;
/// The official science server.
pub const OFFICIAL_HUB: &str = "https://science.swanomaly.org";
/// Entries of the history kept one by one.
const ENTRIES: usize = 200;
/// Data files kept on disk.
const CACHE_BYTES: u64 = 128 << 20;

/// The user's choices. Everything is off until the user turns it on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether this computer takes part.
    pub enabled: bool,
    /// Version of the consent text accepted; 0 for none.
    pub consent: u32,
    /// Science server; empty for the official one.
    pub hub_url: String,
    /// Address of a Discovery Explorer, for the link to one's statistics; empty for none.
    pub explorer_url: String,
    /// Most processor threads; 0 keeps the processor out.
    pub cpu_threads: usize,
    /// Share of the time those threads work, percent.
    pub cpu_percent: u32,
    /// Whether the graphics card computes (never while it mines).
    pub gpu: bool,
    /// Share of the time the graphics card works, percent.
    pub gpu_percent: u32,
    /// Most memory for data and candidates, MiB.
    pub memory_mb: u32,
    /// Most data sent and received per day, MB.
    pub network_mb_per_day: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            enabled: false,
            consent: 0,
            hub_url: String::new(),
            explorer_url: String::new(),
            cpu_threads: 1,
            cpu_percent: 50,
            gpu: false,
            gpu_percent: 50,
            memory_mb: 256,
            network_mb_per_day: 200,
        }
    }
}

impl Settings {
    /// Refuses choices out of bounds, and participation without consent.
    ///
    /// # Errors
    /// A message for the user.
    pub fn check(&self) -> Result<(), String> {
        if self.enabled && self.consent != CONSENT_VERSION {
            return Err("accept the conditions before turning scientific computing on".into());
        }
        if self.cpu_threads > 1024 {
            return Err("too many processor threads".into());
        }
        if !(10..=100).contains(&self.cpu_percent) || !(10..=100).contains(&self.gpu_percent) {
            return Err("the share of time lies between 10 and 100 %".into());
        }
        if !(64..=4096).contains(&self.memory_mb) {
            return Err("the memory limit lies between 64 and 4096 MB".into());
        }
        if !(10..=100_000).contains(&self.network_mb_per_day) {
            return Err("the daily network limit lies between 10 and 100000 MB".into());
        }
        if self.enabled && self.cpu_threads == 0 && !self.gpu {
            return Err("allow the processor or the graphics card".into());
        }
        if !self.hub_url.trim().is_empty() {
            crate::hub::check_url(&self.hub_url)?;
        }
        if !self.explorer_url.trim().is_empty() {
            crate::hub::check_url(&self.explorer_url)?;
        }
        Ok(())
    }

    /// The server used: the chosen one, else the official one.
    #[must_use]
    pub fn hub(&self) -> &str {
        let chosen = self.hub_url.trim().trim_end_matches('/');
        if chosen.is_empty() { OFFICIAL_HUB } else { chosen }
    }
}

/// One unit sent to the hub.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    /// When, Unix seconds.
    pub unix: u64,
    /// Task.
    pub task: String,
    /// Scientific domain.
    pub domain: String,
    /// `processor` or `graphics card`.
    pub device: String,
    /// Candidates computed.
    pub candidates: u32,
    /// The hub's verdict (`ok` is accepted).
    pub verdict: String,
    /// Seconds of work.
    pub seconds: u64,
}

/// The work sent for one task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskWork {
    /// Scientific domain.
    pub domain: String,
    /// What the task is for.
    pub purpose: String,
    /// Units accepted.
    pub accepted: u64,
    /// Units not accepted.
    pub refused: u64,
}

/// The history of this computer's contributions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Units accepted.
    pub accepted: u64,
    /// Units not accepted.
    pub refused: u64,
    /// Candidates of the accepted units.
    pub candidates: u64,
    /// Per task.
    pub tasks: BTreeMap<String, TaskWork>,
    /// The last units, oldest first.
    pub entries: Vec<Entry>,
    /// Day of `day_bytes`, days since 1970.
    pub day: u64,
    /// Data sent and received that day.
    pub day_bytes: u64,
    /// Data sent and received in all.
    pub total_bytes: u64,
    /// What the hub measured, per device.
    pub measured: BTreeMap<String, HubHistory>,
    /// The hub's figures for all volunteers, as last read.
    pub collective: Option<Collective>,
}

impl History {
    /// Adds a judged unit.
    pub fn add(&mut self, entry: Entry, purpose: &str) {
        let ok = entry.verdict == "ok";
        let task = self.tasks.entry(entry.task.clone()).or_default();
        task.domain.clone_from(&entry.domain);
        purpose.clone_into(&mut task.purpose);
        if ok {
            task.accepted += 1;
            self.accepted += 1;
            self.candidates += u64::from(entry.candidates);
        } else {
            task.refused += 1;
            self.refused += 1;
        }
        self.entries.push(entry);
        let excess = self.entries.len().saturating_sub(ENTRIES);
        self.entries.drain(..excess);
    }

    /// Counts `bytes` of traffic on day `day`.
    pub fn traffic(&mut self, day: u64, bytes: u64) {
        if self.day != day {
            (self.day, self.day_bytes) = (day, 0);
        }
        self.day_bytes = self.day_bytes.saturating_add(bytes);
        self.total_bytes = self.total_bytes.saturating_add(bytes);
    }
}

/// An identity and the limit it was registered with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registered {
    /// The hub it belongs to.
    pub hub: String,
    /// Most candidates of a unit it asked for.
    pub max_candidates: u32,
    /// The identity.
    pub identity: Identity,
}

/// The files of scientific computing in the application's data folder.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// The store in `dir`; reads and writes nothing yet.
    #[must_use]
    pub fn new(dir: PathBuf) -> Store {
        Store { dir }
    }

    fn read<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        std::fs::read(self.dir.join(name)).ok().and_then(|j| serde_json::from_slice(&j).ok()).unwrap_or_default()
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
        write_file(&self.dir, name, &json)
    }

    /// The saved choices; the defaults (off) without any.
    #[must_use]
    pub fn settings(&self) -> Settings {
        self.read("science.json")
    }

    /// Saves the choices.
    ///
    /// # Errors
    /// The file cannot be written.
    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        self.write("science.json", settings)
    }

    /// The history.
    #[must_use]
    pub fn history(&self) -> History {
        self.read("science-history.json")
    }

    /// Saves the history.
    ///
    /// # Errors
    /// The file cannot be written.
    pub fn save_history(&self, history: &History) -> Result<(), String> {
        self.write("science-history.json", history)
    }

    /// The identities, per device.
    #[must_use]
    pub fn identities(&self) -> BTreeMap<String, Registered> {
        self.read("science-identity.json")
    }

    /// Saves the identities.
    ///
    /// # Errors
    /// The file cannot be written.
    pub fn save_identities(&self, identities: &BTreeMap<String, Registered>) -> Result<(), String> {
        self.write("science-identity.json", identities)
    }

    fn data_dir(&self) -> PathBuf {
        self.dir.join("science-data")
    }

    fn data_path(&self, sha256: &str) -> PathBuf {
        self.data_dir().join(format!("{sha256}.srec"))
    }

    /// The hashes of the data files held.
    #[must_use]
    pub fn held(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.data_dir()) else { return Vec::new() };
        entries
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".srec")).map(str::to_owned))
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .collect()
    }

    /// The data file of hash `sha256`, if it is held and intact.
    #[must_use]
    pub fn data(&self, sha256: &[u8; 32]) -> Option<Records> {
        let raw = std::fs::read(self.data_path(&hex::encode(sha256))).ok()?;
        Records::parse(&raw).ok().filter(|r| r.sha256 == *sha256)
    }

    /// Keeps a data file whose hash the caller has checked, then drops the oldest files beyond the size kept.
    ///
    /// # Errors
    /// The file cannot be written.
    pub fn keep_data(&self, sha256: &[u8; 32], raw: &[u8]) -> Result<(), String> {
        let kept = hex::encode(sha256);
        write_file(&self.data_dir(), &format!("{kept}.srec"), raw)?;
        let mut files: Vec<_> = self
            .held()
            .into_iter()
            .filter_map(|h| {
                let meta = std::fs::metadata(self.data_path(&h)).ok()?;
                Some((meta.modified().ok()?, meta.len(), h))
            })
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.0));
        let mut total = 0;
        for (_, len, hash) in files {
            total += len;
            if total > CACHE_BYTES && hash != kept {
                let _ = std::fs::remove_file(self.data_path(&hash));
            }
        }
        Ok(())
    }

    /// Removes the history, the identities and the data files (the choices stay).
    pub fn forget(&self) {
        let _ = std::fs::remove_file(self.dir.join("science-history.json"));
        let _ = std::fs::remove_file(self.dir.join("science-identity.json"));
        for h in self.held() {
            let _ = std::fs::remove_file(self.data_path(&h));
        }
        let _ = std::fs::remove_dir(self.data_dir());
    }
}

/// Writes through a temporary file, so that an interruption never leaves half a file.
fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temporary = dir.join(format!("{name}.tmp"));
    std::fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, dir.join(name)).map_err(|e| e.to_string())
}
