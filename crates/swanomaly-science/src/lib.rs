//! Optional volunteer scientific computing of the miner.
//!
//! Off by default: without a saved choice and the user's consent no thread starts, nothing is written and no server is contacted.
//! When on, a client of a science hub trains small candidate models on public data and sends the results back. It is not mining:
//! nothing is paid, and no block, reward, node or consensus rule depends on it. It involves no wallet key or seed. The server sends
//! bounded data and numbers of one known kind of job, never code.

pub mod beside;
pub mod gpu;
pub mod hub;
pub mod priority;
pub mod store;
pub mod unit;
pub mod worker;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

pub use store::{CONSENT_TEXT, CONSENT_VERSION, History, OFFICIAL_HUB, Settings, Store};
pub use worker::{Host, HostFn, State, Status, allowance};

use worker::{Shared, lock};

/// One identity as the screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Identifier {
    /// `processor` or `graphics card`.
    pub device: String,
    /// The pseudonym the server shows in its statistics.
    pub public_id: String,
}

/// Everything the screen shows.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    /// The saved choices.
    pub settings: Settings,
    /// The server in use.
    pub hub: String,
    /// The official server.
    pub official_hub: &'static str,
    /// The text to accept.
    pub consent_text: &'static str,
    /// Its version.
    pub consent_version: u32,
    /// Where the volunteer stands.
    pub status: Status,
    /// Contributions from this computer.
    pub history: History,
    /// Pseudonyms in the server's statistics.
    pub identifiers: Vec<Identifier>,
    /// Link to one's statistics, when a Discovery Explorer address is set.
    pub statistics_link: Option<String>,
    /// Logical cores.
    pub cores: usize,
    /// Whether this build and this computer can compute on a graphics card.
    pub gpu_available: bool,
}

/// Scientific computing of one application: the choices, the history and, when turned on, the volunteer.
pub struct Science {
    shared: Arc<Shared>,
    running: Mutex<Option<Arc<AtomicBool>>>,
}

impl Science {
    /// Scientific computing with its files in `dir`, told by `host` what the application does. Starts only if the saved choices
    /// say so (it resumes after a restart of the application). `ca` is a certificate trusted besides the system's.
    #[must_use]
    pub fn new(dir: PathBuf, host: HostFn, ca: Option<PathBuf>) -> Science {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let shared = Arc::new(Shared {
            store: Store::new(dir),
            status: Mutex::new(Status::default()),
            files: Mutex::new(()),
            host,
            cores,
            ca,
        });
        let science = Science { shared, running: Mutex::new(None) };
        let settings = science.shared.store.settings();
        if settings.enabled && settings.check().is_ok() {
            science.restart(Some(settings));
        }
        science
    }

    /// Stops the run under way, then starts one for `settings`.
    fn restart(&self, settings: Option<Settings>) {
        let mut running = lock(&self.running);
        if let Some(stop) = running.take() {
            stop.store(true, Ordering::Relaxed);
        }
        *lock(&self.shared.status) = Status::default();
        *running = settings.filter(|s| s.enabled).map(|s| worker::start(&self.shared, s));
    }

    /// Whether a volunteer run is on.
    #[must_use]
    pub fn running(&self) -> bool {
        lock(&self.running).is_some()
    }

    /// Saves the choices and applies them at once.
    ///
    /// # Errors
    /// Choices out of bounds, participation without consent, or a file that cannot be written.
    pub fn save(&self, settings: &Settings) -> Result<(), String> {
        settings.check()?;
        self.shared.store.save_settings(settings)?;
        self.restart(Some(settings.clone()));
        Ok(())
    }

    /// Removes the history, the identities and the data files of this computer.
    ///
    /// # Errors
    /// Refused while taking part.
    pub fn forget(&self) -> Result<(), String> {
        if self.running() {
            return Err("turn scientific computing off first".into());
        }
        let _held = lock(&self.shared.files);
        self.shared.store.forget();
        Ok(())
    }

    /// What the screen shows. Reads only.
    #[must_use]
    pub fn view(&self) -> View {
        let settings = self.shared.store.settings();
        let identifiers: Vec<Identifier> = self
            .shared
            .store
            .identities()
            .into_iter()
            .filter_map(|(device, r)| r.identity.public_id.map(|public_id| Identifier { device, public_id }))
            .collect();
        let explorer = settings.explorer_url.trim().trim_end_matches('/');
        let statistics_link = (!explorer.is_empty() && !identifiers.is_empty()).then(|| {
            let ids: Vec<&str> = identifiers.iter().map(|i| i.public_id.as_str()).collect();
            format!("{explorer}/#/science?worker={}", ids.join(","))
        });
        View {
            hub: settings.hub().to_owned(),
            official_hub: OFFICIAL_HUB,
            consent_text: CONSENT_TEXT,
            consent_version: CONSENT_VERSION,
            status: lock(&self.shared.status).clone(),
            history: self.shared.store.history(),
            identifiers,
            statistics_link,
            cores: self.shared.cores,
            gpu_available: gpu_present(),
            settings,
        }
    }
}

/// Whether a card the kernel runs on is there; asked of the driver once.
fn gpu_present() -> bool {
    static PRESENT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PRESENT.get_or_init(gpu::available)
}

impl Drop for Science {
    fn drop(&mut self) {
        self.restart(None);
    }
}
