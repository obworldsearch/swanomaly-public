//! The application's side of the optional scientific computing (`swanomaly-science`): what the miner is doing with the machine, so
//! that science only takes what mining leaves. Mining never waits for science and never reads anything from it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use swanomaly_science::{Host, Science};

use crate::{DeviceSettings, Running, devices};

/// What a mining run was started with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct MiningUse {
    threads: usize,
    gpu: bool,
}

impl MiningUse {
    /// The use of a run with `devices` and a power profile of `threads` processor threads. With the card alone, one thread feeds it.
    pub(crate) fn of(devices: &DeviceSettings, threads: usize) -> MiningUse {
        MiningUse { threads: if devices.cpu_enabled { threads } else { 1 }, gpu: devices.gpu_enabled }
    }

    #[cfg(test)]
    pub(crate) fn used(self) -> (usize, bool) {
        (self.threads, self.gpu)
    }
}

/// The parts of the application science looks at. It changes none of them.
pub(crate) struct Watched {
    pub(crate) miner: Arc<Mutex<Option<Running>>>,
    pub(crate) mining_use: Arc<Mutex<MiningUse>>,
    pub(crate) measuring: Arc<AtomicBool>,
    pub(crate) heat_paused: Arc<AtomicBool>,
    pub(crate) temp_limit: Arc<AtomicU32>,
}

impl Watched {
    /// What the application does right now.
    pub(crate) fn host(&self) -> Host {
        let mining = self.miner.lock().is_ok_and(|m| m.as_ref().is_some_and(|r| !r.task.is_finished()));
        let used = if mining { self.mining_use.lock().map_or_default(|u| *u) } else { MiningUse::default() };
        let hot = self.heat_paused.load(Ordering::Relaxed)
            || devices::too_hot(devices::cpu_temperature(), self.temp_limit.load(Ordering::Relaxed), false);
        let pause = if self.measuring.load(Ordering::Relaxed) {
            Some("a benchmark is running".to_owned())
        } else if hot {
            Some("the processor is too hot".to_owned())
        } else {
            None
        };
        Host { mining_threads: used.threads, gpu_mining: used.gpu, pause }
    }
}

/// Scientific computing with its files beside the application's. It does nothing unless the saved choices turned it on.
/// `SWANOMALY_SCIENCE_CA` names a certificate trusted besides the system's (a test server).
pub(crate) fn start(dir: PathBuf, watched: Watched) -> Science {
    let ca = std::env::var_os("SWANOMALY_SCIENCE_CA").map(PathBuf::from);
    Science::new(dir, Arc::new(move || watched.host()), ca)
}
