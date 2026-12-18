//! # engine-loader
//!
//! Loads a table engine library (C ABI v1, Appendix B.8) and exposes it as a safe
//! [`swanomaly_tsf::Engine`]. This crate and the engine libraries are the only places that cross
//! the C boundary; every `unsafe` block states why it holds (ADR 0021).
//!
//! An engine keeps its state per process, so one library is loaded at most once at a time
//! (`AlreadyLoaded` otherwise) and a [`NativeEngine`] is used from one thread; the engine spreads
//! each batch over the cores or the device itself.

pub mod train_gpu;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use engine_abi::{ABI_VERSION, AurResult, AurSeed, status, symbols};
use swanomaly_tsf::{Engine, EngineResult, SimError};

type AbiVersionFn = unsafe extern "C" fn() -> i32;
type InitFn = unsafe extern "C" fn(u32, u32, i64, u32) -> i32;
type RunBatchFn = unsafe extern "C" fn(*const AurSeed, u32, *mut AurResult) -> i32;
type ShutdownFn = unsafe extern "C" fn();
type SetThreadsFn = unsafe extern "C" fn(i32);

/// Libraries currently loaded by this process.
static LOADED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Loading failures.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The dynamic loader refused the file or a symbol is missing.
    #[error("cannot load engine: {0}")]
    Library(#[from] libloading::Error),
    /// The library implements another ABI version.
    #[error("engine ABI version {0}, expected {ABI_VERSION}")]
    AbiVersion(i32),
    /// The library is already loaded in this process.
    #[error("engine library already loaded")]
    AlreadyLoaded,
    /// The library refused the table, rarity or device.
    #[error("engine refused initialisation (status {0})")]
    Init(i32),
}

/// A loaded engine library for one table version.
pub struct NativeEngine {
    path: PathBuf,
    table: (u32, u32),
    device: u32,
    rarity: Option<i64>,
    init: InitFn,
    run_batch: RunBatchFn,
    shutdown: ShutdownFn,
    /// Optional symbol: engines built before it existed do not have it.
    set_threads: Option<SetThreadsFn>,
    seeds: Vec<AurSeed>,
    results: Vec<AurResult>,
    // Last field: dropped after `shutdown` ran in `Drop`.
    _library: libloading::Library,
}

impl std::fmt::Debug for NativeEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeEngine").field("path", &self.path).field("table", &self.table).finish_non_exhaustive()
    }
}

impl NativeEngine {
    /// Loads `path` for `(table_id, version)` on `device` (0 = CPU or first GPU), checks the ABI
    /// version and initialises it at `rarity_bits`.
    pub fn load(
        path: &Path,
        table_id: u32,
        version: u32,
        device: u32,
        rarity_bits: i64,
    ) -> Result<NativeEngine, LoadError> {
        let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if !LOADED.lock().map_err(|_| LoadError::AlreadyLoaded)?.insert(key.clone()) {
            return Err(LoadError::AlreadyLoaded);
        }
        let engine = Self::open(&key, table_id, version, device, rarity_bits);
        if engine.is_err()
            && let Ok(mut loaded) = LOADED.lock()
        {
            loaded.remove(&key);
        }
        engine
    }

    fn open(
        path: &Path,
        table_id: u32,
        version: u32,
        device: u32,
        rarity_bits: i64,
    ) -> Result<NativeEngine, LoadError> {
        // SAFETY: loading runs the library's initialisers. Engine libraries come from packages
        // whose hash matches the on-chain registry and whose release signature verified
        // (swanomaly-pkg), which is the trust the protocol places in them (§9.12).
        let library = unsafe { libloading::Library::new(path) }?;
        // SAFETY: the symbols have the signatures of the B.8 header, which ABI version 1 fixes.
        let (abi, init, run_batch, shutdown) = unsafe {
            (
                *library.get::<AbiVersionFn>(symbols::ABI_VERSION)?,
                *library.get::<InitFn>(symbols::INIT)?,
                *library.get::<RunBatchFn>(symbols::RUN_BATCH)?,
                *library.get::<ShutdownFn>(symbols::SHUTDOWN)?,
            )
        };
        // SAFETY: the optional symbol has the signature `void (int32_t)` when present.
        let set_threads = unsafe { library.get::<SetThreadsFn>(symbols::SET_THREADS).ok().map(|s| *s) };
        // SAFETY: `aur_engine_abi_version` takes no argument and only returns a constant.
        let v = unsafe { abi() };
        if v != ABI_VERSION {
            return Err(LoadError::AbiVersion(v));
        }
        let mut engine = NativeEngine {
            path: path.to_path_buf(),
            table: (table_id, version),
            device,
            rarity: None,
            init,
            run_batch,
            shutdown,
            set_threads,
            seeds: Vec::new(),
            results: Vec::new(),
            _library: library,
        };
        engine.set_rarity(rarity_bits)?;
        Ok(engine)
    }

    /// Caps the worker threads this engine starts inside one batch (0 = every core). Returns `false` when the library is older than the
    /// symbol and so keeps using every core.
    pub fn set_threads(&mut self, threads: usize) -> bool {
        let Some(f) = self.set_threads else { return false };
        let n = i32::try_from(threads).unwrap_or(i32::MAX);
        // SAFETY: a plain integer argument; the library is loaded for the lifetime of `self`.
        unsafe { f(n) };
        true
    }

    fn set_rarity(&mut self, rarity_bits: i64) -> Result<(), LoadError> {
        if self.rarity == Some(rarity_bits) {
            return Ok(());
        }
        // SAFETY: plain integer arguments; the library is loaded for the lifetime of `self`.
        let rc = unsafe { (self.init)(self.table.0, self.table.1, rarity_bits, self.device) };
        if rc != status::OK {
            self.rarity = None;
            return Err(LoadError::Init(rc));
        }
        self.rarity = Some(rarity_bits);
        Ok(())
    }
}

impl Engine for NativeEngine {
    fn table(&self) -> (u32, u32) {
        self.table
    }

    fn run_batch(&mut self, seeds: &[[u8; 32]], rarity_bits: i64, out: &mut [EngineResult]) -> Result<(), SimError> {
        if out.len() < seeds.len() {
            return Err(SimError::Unsupported);
        }
        self.set_rarity(rarity_bits).map_err(|_| SimError::Unsupported)?;
        let count = u32::try_from(seeds.len()).map_err(|_| SimError::Unsupported)?;
        self.seeds.clear();
        self.seeds.extend(seeds.iter().map(|s| AurSeed { seed: *s }));
        self.results.clear();
        self.results.resize(seeds.len(), AurResult::default());
        // SAFETY: both buffers hold exactly `count` elements, are distinct allocations, and stay
        // alive and unaliased for the duration of the call.
        let rc = unsafe { (self.run_batch)(self.seeds.as_ptr(), count, self.results.as_mut_ptr()) };
        if rc != status::OK {
            return Err(SimError::Unsupported);
        }
        for (o, r) in out.iter_mut().zip(&self.results) {
            *o = EngineResult {
                trace_digest: r.trace_digest,
                meets_block_rarity: r.meets_block_rarity == 1,
                meets_share_rarity: r.meets_share_rarity == 1,
            };
        }
        Ok(())
    }
}

impl Drop for NativeEngine {
    fn drop(&mut self) {
        // SAFETY: the library is still loaded (`_library` drops after this body).
        unsafe { (self.shutdown)() };
        if let Ok(mut loaded) = LOADED.lock() {
            loaded.remove(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_libraries_are_reported_and_released() {
        let path = Path::new("/nonexistent/libengine.so");
        assert!(matches!(NativeEngine::load(path, 1011, 1, 0, 0), Err(LoadError::Library(_))));
        assert!(LOADED.lock().unwrap().is_empty(), "a failed load does not hold the slot");
    }
}
