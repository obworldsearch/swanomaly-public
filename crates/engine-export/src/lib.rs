//! # engine-export
//!
//! One implementation of the engine C ABI v1 (Appendix B.8) for **any** table simulator, so that a table's engine library is a few lines: a `cdylib` crate that calls
//! [`export_engine!`] with the table's simulator type, checkpoint count and calibration. ATM-11's engine (`tables/atm-11/v1/engine`) was written by hand with the same logic;
//! this crate is that logic made generic, so the other launch tables can be packaged without copying 150 lines each.
//!
//! The ABI keeps state per process: `init` selects the table and the rarity, `run_batch` spreads a batch over every core (threads take the next attempt from a shared counter),
//! `shutdown` releases everything. The engine returns only the trace digest and the two rarity verdicts: S and the thresholds never cross the interface (§12.5).
//!
//! **GPU.** A library built with a CUDA backend (`gpu = (count, run)` in [`export_engine!`]) serves device indices 1 and above as well: index `k` is CUDA device `k - 1`.
//! The kernels are not consensus. They are wrapped as comparable projects wrap their own: (1) `init` runs a startup self-test of the device against the CPU reference on fixed seeds and refuses
//! the device if one trace digest or S differs; (2) every attempt the device reports as a hit (block or share rarity) is re-executed on the CPU reference, and a
//! difference fails the batch and switches the device off for the rest of the process. The committee re-executes every submitted block anyway (§8.2).
//!
//! The CUDA backend is not linked: the engine library embeds the table's device-only fat binary (`crates/engine-cuda/out/<name>.fatbin`) and loads it at run time through the
//! NVIDIA driver (`nvcuda.dll` / `libcuda.so.1`, `crates/engine-cuda-driver`): `cuda_driver_backend!("<name>")` defines the two C functions of [`GpuBackend`]. No CUDA toolkit is
//! needed to build or to run the engine, and no driver means no device (`init` on a GPU index answers `NO_DEVICE`), never a crash.
//!
//! The only `unsafe` here is the raw-pointer handling of `run_batch`, with a SAFETY comment on every block (ADR 0021).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use engine_abi::{AurResult, AurSeed, status};
use swanomaly_tsf::{CalibrationCurve, Engine, EngineResult, Outcome, ReferenceEngine, Simulator};

/// Worker threads an engine may start inside one batch; 0 = every core (`aur_engine_set_threads`, set by the miner from its thread setting).
static ENGINE_THREADS: AtomicUsize = AtomicUsize::new(0);

/// Sets the thread cap of this engine library (0 = every core). Negative values count as 0.
pub fn set_threads(threads: i32) {
    ENGINE_THREADS.store(usize::try_from(threads).unwrap_or(0), Ordering::Relaxed);
}

/// The worker threads a batch of `work` items may use: the cap if one was set, else every core, never more than the items.
fn worker_threads(work: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let cap = match ENGINE_THREADS.load(Ordering::Relaxed) {
        0 => cores,
        n => n.min(cores),
    };
    cap.min(work).max(1)
}

/// Share rarity is the block rarity minus 4 bits (B.8, §6.6).
const SHARE_OFFSET: i64 = 4 * 65_536;
/// Attempts per device call (bounds the device memory: 32 + 32 + 8 bytes per attempt).
const GPU_CHUNK: usize = 1 << 16;
/// Attempts of the startup self-test.
const SELF_TEST: usize = 64;

/// The two C functions of a table's CUDA backend (`crates/engine-cuda`): the number of CUDA devices, and one batch on a device (0-based) that writes, per seed, the trace
/// digest (32 bytes) and the extreme S (`i64`). Returns 0 on success.
#[derive(Clone, Copy)]
pub struct GpuBackend {
    /// Number of CUDA devices (0 if none or no driver).
    pub device_count: unsafe extern "C" fn() -> i32,
    /// One batch on a device: `(device, seeds, count, digests, s)`.
    pub run: unsafe extern "C" fn(i32, *const u8, u32, *mut u8, *mut i64) -> i32,
}

#[cfg(feature = "cuda")]
#[doc(hidden)]
pub use engine_cuda_driver as cuda_driver;

/// Defines the two C functions of a table's CUDA backend (`swn_cuda_device_count`, `swn_cuda_run`, the [`GpuBackend`] shape) over the fat binary `$SWN_CUDA_DIR/<name>.fatbin`
/// (built by `tools/build-cuda-fatbins.sh`), embedded in the library and loaded through the CUDA driver API on first use: `cuda_driver_backend!("fin01")`. Needs the `cuda` feature
/// and `SWN_CUDA_DIR` in the environment of the engine crate's build.
#[cfg(feature = "cuda")]
#[macro_export]
macro_rules! cuda_driver_backend {
    ($name:literal) => {
        static SWN_CUDA_BACKEND: $crate::cuda_driver::TableBackend =
            $crate::cuda_driver::TableBackend::new(include_bytes!(concat!(
                env!(
                    "SWN_CUDA_DIR",
                    "feature `cuda` needs SWN_CUDA_DIR (crates/engine-cuda/out, from tools/build-cuda-fatbins.sh)"
                ),
                "/",
                $name,
                ".fatbin"
            )));

        /// `swn_cuda_device_count`: the number of CUDA devices (0 without an NVIDIA driver).
        pub unsafe extern "C" fn swn_cuda_device_count() -> i32 {
            SWN_CUDA_BACKEND.device_count()
        }

        /// `swn_cuda_run`: one batch on a CUDA device (0-based); 0 on success.
        ///
        /// # Safety
        /// `seeds` holds `32 * n` bytes, `digests` `32 * n` bytes and `s` `n` values.
        pub unsafe extern "C" fn swn_cuda_run(
            device: i32,
            seeds: *const u8,
            n: u32,
            digests: *mut u8,
            s: *mut i64,
        ) -> i32 {
            // SAFETY: the buffer sizes are the contract of `GpuBackend::run`, upheld by its only caller (`gpu_batch`).
            unsafe { SWN_CUDA_BACKEND.run(device, seeds, n, digests, s) }
        }
    };
}

/// What `init` keeps: the embedded calibration curve and the rarity.
pub struct EngineState {
    curve: CalibrationCurve,
    rarity_bits: i64,
    /// The CUDA device (0-based) and its backend, when the engine was initialised on a GPU.
    gpu: Option<(i32, GpuBackend)>,
    /// Set when a GPU result disagreed with the CPU reference: the device is not used again.
    gpu_off: AtomicBool,
}

/// The per-process slot of an engine library.
pub type Slot = Mutex<Option<EngineState>>;

/// A fresh empty slot (a `const`, so a library can hold it in a `static`).
#[must_use]
pub const fn new_slot() -> Slot {
    Mutex::new(None)
}

/// The calibration curve of a table's generated `calibration` module, if the table is calibrated.
#[must_use]
pub fn curve_of(calibrated: bool, cal_min: i64, cal_max: i64, thresholds: &[i64]) -> Option<CalibrationCurve> {
    calibrated.then(|| CalibrationCurve { cal_min, cal_max, thresholds: thresholds.to_vec() })
}

/// `aur_engine_init` for a simulator `S` with `K` checkpoints, with an optional CUDA backend: device 0 is the whole CPU, device `k` ≥ 1 is CUDA device `k - 1` (after the
/// self-test of the module documentation).
#[allow(clippy::too_many_arguments, reason = "the C ABI arguments plus the table, its curve and the backend")]
pub fn init_with<S: Simulator<K>, const K: usize>(
    slot: &Slot,
    table: (u32, u32),
    curve: Option<CalibrationCurve>,
    table_id: u32,
    version: u32,
    rarity_bits: i64,
    device_index: u32,
    backend: Option<GpuBackend>,
) -> i32 {
    if (table_id, version) != table {
        return status::WRONG_TABLE;
    }
    let Some(curve) = curve.filter(|c| c.threshold(rarity_bits).is_some()) else {
        return status::UNSUPPORTED_RARITY;
    };
    let gpu = if device_index == 0 {
        None
    } else {
        let Some(b) = backend else { return status::NO_DEVICE };
        // SAFETY: the backend function takes no argument and only queries the CUDA runtime.
        let count = unsafe { (b.device_count)() };
        let device = i32::try_from(device_index - 1).unwrap_or(i32::MAX);
        if device >= count {
            return status::NO_DEVICE;
        }
        if !self_test::<S, K>(device, b) {
            return status::FAILED;
        }
        Some((device, b))
    };
    match slot.lock() {
        Ok(mut state) => {
            *state = Some(EngineState { curve, rarity_bits, gpu, gpu_off: AtomicBool::new(false) });
            status::OK
        }
        Err(_) => status::FAILED,
    }
}

/// Fixed seeds of the startup self-test.
fn self_test_seeds() -> Vec<[u8; 32]> {
    (0..SELF_TEST)
        .map(|i| {
            let mut s = [0u8; 32];
            for (j, b) in s.iter_mut().enumerate() {
                *b = u8::try_from((i * 37 + j * 11 + 5) % 251).unwrap_or(0);
            }
            s
        })
        .collect()
}

/// S value a kernel writes when an attempt exceeds the scratch memory of its thread (e.g. a very large ETAS cascade): the attempt is then computed on the CPU.
const GPU_FALLBACK: i64 = i64::MIN;

/// Runs a batch of seeds on the device and returns the digests and S, or `None` if the device call fails. Attempts the kernel could not hold
/// (`GPU_FALLBACK`) are computed on the CPU reference.
fn gpu_batch<S: Simulator<K>, const K: usize>(
    device: i32,
    b: GpuBackend,
    seeds: &[AurSeed],
) -> Option<(Vec<[u8; 32]>, Vec<i64>)> {
    let n = u32::try_from(seeds.len()).ok()?;
    let mut digests = vec![[0u8; 32]; seeds.len()];
    let mut s = vec![0i64; seeds.len()];
    // SAFETY: `AurSeed` is a `repr(C)` struct of one 32-byte array, so the slice is `n` × 32 readable bytes; `digests` holds `n` × 32 and `s` `n` writable values.
    let rc = unsafe { (b.run)(device, seeds.as_ptr().cast(), n, digests.as_mut_ptr().cast(), s.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    for ((seed, d), s) in seeds.iter().zip(digests.iter_mut()).zip(s.iter_mut()) {
        if *s == GPU_FALLBACK {
            let mut outcome = Outcome::<K>::default();
            S::run(&seed.seed, &mut outcome).ok()?;
            *d = outcome.trace_digest();
            *s = outcome.extreme_s.raw();
            outcome.wipe();
        }
    }
    Some((digests, s))
}

/// The device must reproduce the CPU reference bit for bit on the fixed seeds (trace digest and S).
fn self_test<S: Simulator<K>, const K: usize>(device: i32, b: GpuBackend) -> bool {
    let seeds: Vec<AurSeed> = self_test_seeds().into_iter().map(|seed| AurSeed { seed }).collect();
    let Some((digests, s)) = gpu_batch::<S, K>(device, b, &seeds) else { return false };
    seeds.iter().zip(digests.iter().zip(&s)).all(|(seed, (d, s))| {
        let mut outcome = Outcome::<K>::default();
        S::run(&seed.seed, &mut outcome).is_ok() && outcome.trace_digest() == *d && outcome.extreme_s.raw() == *s
    })
}

/// `aur_engine_shutdown`.
pub fn shutdown(slot: &Slot) {
    if let Ok(mut state) = slot.lock() {
        *state = None;
    }
}

/// `aur_engine_run_batch` for a simulator `S` with `K` checkpoints.
///
/// # Safety
///
/// `seeds` must point to `count` readable seeds and `out` to `count` writable results, and the two buffers must not overlap (the ABI contract of B.8).
pub unsafe fn run_batch_raw<S: Simulator<K> + Send, const K: usize>(
    slot: &Slot,
    seeds: *const AurSeed,
    count: u32,
    out: *mut AurResult,
) -> i32 {
    let Ok(n) = usize::try_from(count) else { return status::BAD_ARGUMENT };
    if n == 0 {
        return status::OK;
    }
    if seeds.is_null() || out.is_null() {
        return status::BAD_ARGUMENT;
    }
    // SAFETY: the caller guarantees `count` readable seeds behind `seeds` (ABI contract).
    let seeds = unsafe { std::slice::from_raw_parts(seeds, n) };
    // SAFETY: the caller guarantees `count` writable results behind `out`, not overlapping `seeds`.
    let out = unsafe { std::slice::from_raw_parts_mut(out, n) };
    let Ok(state) = slot.lock() else { return status::FAILED };
    let Some(state) = state.as_ref() else { return status::NOT_INITIALISED };
    if let Some((device, backend)) = state.gpu.filter(|_| !state.gpu_off.load(Ordering::Relaxed)) {
        return run_gpu::<S, K>(state, device, backend, seeds, out);
    }
    run::<S, K>(state, seeds, out)
}

/// A batch on the device, in chunks. Every hit is re-executed on the CPU reference: a difference fails the batch and turns the device off.
fn run_gpu<S: Simulator<K> + Send, const K: usize>(
    state: &EngineState,
    device: i32,
    backend: GpuBackend,
    seeds: &[AurSeed],
    out: &mut [AurResult],
) -> i32 {
    let (Some(block), share) =
        (state.curve.threshold(state.rarity_bits), state.curve.threshold(state.rarity_bits - SHARE_OFFSET))
    else {
        return status::UNSUPPORTED_RARITY;
    };
    for (seed_chunk, out_chunk) in seeds.chunks(GPU_CHUNK).zip(out.chunks_mut(GPU_CHUNK)) {
        let Some((digests, s)) = gpu_batch::<S, K>(device, backend, seed_chunk) else {
            state.gpu_off.store(true, Ordering::Relaxed);
            return status::FAILED;
        };
        let mut hits: Vec<usize> = Vec::new();
        for (i, (((_, result), d), s)) in seed_chunk.iter().zip(out_chunk.iter_mut()).zip(&digests).zip(&s).enumerate()
        {
            let s = swanomaly_fixmath::Fx64::from_raw(*s);
            let hit_block = s >= block;
            let hit_share = share.is_some_and(|t| s >= t);
            if hit_block || hit_share {
                hits.push(i);
            }
            *result = AurResult {
                trace_digest: *d,
                meets_block_rarity: u8::from(hit_block),
                meets_share_rarity: u8::from(hit_share),
            };
        }
        // Every hit is re-executed on the CPU reference, spread over the cores (at low rarities hits are frequent).
        let threads = worker_threads(hits.len());
        let next = AtomicUsize::new(0);
        let bad = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let (hits, next, bad, seed_chunk, digests, s) = (&hits, &next, &bad, seed_chunk, &digests, &s);
                scope.spawn(move || {
                    while let Some(&i) = hits.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let mut outcome = Outcome::<K>::default();
                        let ok = S::run(&seed_chunk[i].seed, &mut outcome).is_ok()
                            && outcome.trace_digest() == digests[i]
                            && outcome.extreme_s.raw() == s[i];
                        outcome.wipe();
                        if !ok {
                            bad.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                });
            }
        });
        if bad.load(Ordering::Relaxed) {
            state.gpu_off.store(true, Ordering::Relaxed);
            return status::FAILED;
        }
    }
    status::OK
}

fn run<S: Simulator<K> + Send, const K: usize>(state: &EngineState, seeds: &[AurSeed], out: &mut [AurResult]) -> i32 {
    let threads = worker_threads(seeds.len());
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let per_thread: Vec<Vec<(usize, AurResult)>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                let (next, failed) = (&next, &failed);
                scope.spawn(move || {
                    let mut engine = ReferenceEngine::<S, K>::new(state.curve.clone());
                    let mut done = Vec::new();
                    let mut result = [EngineResult::default()];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(seed) = seeds.get(i) else { break };
                        if engine.run_batch(&[seed.seed], state.rarity_bits, &mut result).is_err() {
                            failed.store(true, Ordering::Relaxed);
                            break;
                        }
                        let [r] = result;
                        done.push((
                            i,
                            AurResult {
                                trace_digest: r.trace_digest,
                                meets_block_rarity: u8::from(r.meets_block_rarity),
                                meets_share_rarity: u8::from(r.meets_share_rarity),
                            },
                        ));
                    }
                    done
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap_or_default()).collect()
    });
    for (i, r) in per_thread.into_iter().flatten() {
        if let Some(slot) = out.get_mut(i) {
            *slot = r;
        }
    }
    if failed.load(Ordering::Relaxed) { status::FAILED } else { status::OK }
}

/// Exports the four C ABI functions for a table: `export_engine!(Simulator, CHECKPOINTS, calibration_module)`; the calibration module is the table's generated
/// `calibration` module (`CALIBRATED`, `CURVE_MIN`, `CURVE_MAX`, `CURVE`). The calling crate must be a `cdylib` and allow `unsafe_code`.
#[macro_export]
macro_rules! export_engine {
    ($sim:ty, $k:expr, $cal:path) => {
        $crate::export_engine!(@impl $sim, $k, $cal, None);
    };
    ($sim:ty, $k:expr, $cal:path, gpu = ($count:path, $run:path)) => {
        $crate::export_engine!(@impl $sim, $k, $cal, Some($crate::GpuBackend { device_count: $count, run: $run }));
    };
    (@impl $sim:ty, $k:expr, $cal:path, $backend:expr) => {
        static SLOT: $crate::Slot = $crate::new_slot();

        /// `int32_t aur_engine_abi_version(void)`: 1.
        #[unsafe(no_mangle)]
        pub extern "C" fn aur_engine_abi_version() -> i32 {
            ::engine_abi::ABI_VERSION
        }

        /// `int32_t aur_engine_init(table_id, version, rarity_bits, device_index)`.
        #[unsafe(no_mangle)]
        pub extern "C" fn aur_engine_init(table_id: u32, version: u32, rarity_bits: i64, device_index: u32) -> i32 {
            use $cal as cal;
            $crate::init_with::<$sim, { $k }>(
                &SLOT,
                (
                    <$sim as ::swanomaly_tsf::Simulator<{ $k }>>::TABLE_ID,
                    <$sim as ::swanomaly_tsf::Simulator<{ $k }>>::VERSION,
                ),
                $crate::curve_of(cal::CALIBRATED, cal::CURVE_MIN, cal::CURVE_MAX, cal::CURVE),
                table_id,
                version,
                rarity_bits,
                device_index,
                $backend,
            )
        }

        /// `int32_t aur_engine_run_batch(const aur_seed_t *seeds, uint32_t count, aur_result_t *out)`.
        ///
        /// # Safety
        ///
        /// `seeds` must point to `count` readable seeds and `out` to `count` writable results, not overlapping (the ABI contract of B.8).
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn aur_engine_run_batch(
            seeds: *const ::engine_abi::AurSeed,
            count: u32,
            out: *mut ::engine_abi::AurResult,
        ) -> i32 {
            // SAFETY: the same contract, forwarded.
            unsafe { $crate::run_batch_raw::<$sim, { $k }>(&SLOT, seeds, count, out) }
        }

        /// `void aur_engine_shutdown(void)`.
        #[unsafe(no_mangle)]
        pub extern "C" fn aur_engine_shutdown() {
            $crate::shutdown(&SLOT);
        }

        /// `void aur_engine_set_threads(int32_t threads)` (optional): caps the worker threads started inside one batch, 0 = every core.
        #[unsafe(no_mangle)]
        pub extern "C" fn aur_engine_set_threads(threads: i32) {
            $crate::set_threads(threads);
        }
    };
}

/// Test support for engine libraries: the golden vectors of a table through the ABI functions.
pub mod testing {
    use engine_abi::{AurResult, AurSeed, status};

    /// Runs the first `count` golden vectors of `golden` (the table's `GOLDEN_V*` document) through `run` (the library's `run_batch`) and returns
    /// `(matching trace digests, vectors run)`. The engine must already be initialised.
    pub fn golden_matches(
        golden: &str,
        count: usize,
        run: impl Fn(&[AurSeed], &mut [AurResult]) -> i32,
    ) -> (usize, usize) {
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(golden) else { return (0, 0) };
        let hex32 = |v: &serde_json::Value| -> Option<[u8; 32]> { hex::decode(v.as_str()?).ok()?.try_into().ok() };
        let vectors: Vec<(AurSeed, [u8; 32])> = doc["vectors"].as_array().map_or_else(Vec::new, |a| {
            a.iter().filter_map(|v| Some((AurSeed { seed: hex32(&v["seed"])? }, hex32(&v["trace_digest"])?))).collect()
        });
        let vectors = &vectors[..count.min(vectors.len())];
        let seeds: Vec<AurSeed> = vectors.iter().map(|(s, _)| *s).collect();
        let mut out = vec![AurResult::default(); seeds.len()];
        if run(&seeds, &mut out) != status::OK {
            return (0, vectors.len());
        }
        (vectors.iter().zip(&out).filter(|((_, d), r)| r.trace_digest == *d).count(), vectors.len())
    }
}

#[cfg(test)]
mod thread_cap_tests {
    use super::{set_threads, worker_threads};

    /// One test, because the cap is a process-wide setting: the thread count follows the cap, never exceeds the work, and 0 means every core.
    #[test]
    fn the_thread_cap_limits_a_batch() {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        set_threads(0);
        assert_eq!(worker_threads(1 << 20), cores);
        assert_eq!(worker_threads(1), 1);
        set_threads(1);
        assert_eq!(worker_threads(1 << 20), 1);
        set_threads(2);
        assert_eq!(worker_threads(1 << 20), 2.min(cores));
        assert_eq!(worker_threads(1), 1);
        // a cap above the cores is the cores; a negative cap means no cap
        set_threads(i32::MAX);
        assert_eq!(worker_threads(1 << 20), cores);
        set_threads(-5);
        assert_eq!(worker_threads(1 << 20), cores);
        set_threads(0);
    }
}
