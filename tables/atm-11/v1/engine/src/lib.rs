//! # ATM-11 v1 engine library
//!
//! The ATM-11 v1 reference simulator behind the engine C ABI
//! v1 (Appendix B.8), built as a shared library and shipped in `atm-11-v1.aurpkg`. It spreads a
//! batch over every core, embeds the calibration curve, and returns only D and the two rarity
//! verdicts: S and the thresholds never cross the interface (§12.5). Release builds are stripped
//! and link-time optimised (§9.12).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use engine_abi::{ABI_VERSION, AurResult, AurSeed, status};
use swanomaly_tsf::{CalibrationCurve, Engine, EngineResult, ReferenceEngine, Simulator};
use table_atm_11_v1::{Atm11, CHECKPOINTS, calibration};

struct State {
    curve: CalibrationCurve,
    rarity_bits: i64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn embedded_curve() -> Option<CalibrationCurve> {
    calibration::CALIBRATED.then(|| CalibrationCurve {
        cal_min: calibration::CURVE_MIN,
        cal_max: calibration::CURVE_MAX,
        thresholds: calibration::CURVE.to_vec(),
    })
}

/// `int32_t aur_engine_abi_version(void)`: 1.
#[unsafe(no_mangle)]
pub extern "C" fn aur_engine_abi_version() -> i32 {
    ABI_VERSION
}

/// `int32_t aur_engine_init(table_id, version, rarity_bits, device_index)`. Device 0 is the
/// whole CPU; the call may be repeated when the rarity changes.
#[unsafe(no_mangle)]
pub extern "C" fn aur_engine_init(table_id: u32, version: u32, rarity_bits: i64, device_index: u32) -> i32 {
    if (table_id, version) != (Atm11::TABLE_ID, Atm11::VERSION) {
        return status::WRONG_TABLE;
    }
    if device_index != 0 {
        return status::NO_DEVICE;
    }
    let Some(curve) = embedded_curve().filter(|c| c.threshold(rarity_bits).is_some()) else {
        return status::UNSUPPORTED_RARITY;
    };
    match STATE.lock() {
        Ok(mut state) => {
            *state = Some(State { curve, rarity_bits });
            status::OK
        }
        Err(_) => status::FAILED,
    }
}

/// `int32_t aur_engine_run_batch(const aur_seed_t *seeds, uint32_t count, aur_result_t *out)`.
///
/// # Safety
///
/// `seeds` must point to `count` readable seeds and `out` to `count` writable results, and the
/// two buffers must not overlap (the ABI contract of B.8).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aur_engine_run_batch(seeds: *const AurSeed, count: u32, out: *mut AurResult) -> i32 {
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
    let Ok(state) = STATE.lock() else { return status::FAILED };
    let Some(state) = state.as_ref() else { return status::NOT_INITIALISED };
    run(state, seeds, out)
}

/// `void aur_engine_shutdown(void)`.
#[unsafe(no_mangle)]
pub extern "C" fn aur_engine_shutdown() {
    if let Ok(mut state) = STATE.lock() {
        *state = None;
    }
}

/// Runs the batch on every core. Threads take the next attempt from a shared counter, so cores
/// of uneven speed (hyperthreads, turbo) finish together instead of waiting for the slowest
/// fixed slice.
fn run(state: &State, seeds: &[AurSeed], out: &mut [AurResult]) -> i32 {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get).min(seeds.len()).max(1);
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let per_thread: Vec<Vec<(usize, AurResult)>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                let (next, failed) = (&next, &failed);
                scope.spawn(move || {
                    let mut engine = ReferenceEngine::<Atm11, CHECKPOINTS>::new(state.curve.clone());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_abi_reproduces_the_reference_simulator() {
        use swanomaly_tsf::Outcome;
        assert_eq!(aur_engine_abi_version(), 1);
        assert_eq!(aur_engine_init(1012, 1, 9 * 65_536, 0), status::WRONG_TABLE);
        assert_eq!(aur_engine_init(1011, 1, 9 * 65_536, 1), status::NO_DEVICE);
        assert_eq!(aur_engine_init(1011, 1, 90 * 65_536, 0), status::UNSUPPORTED_RARITY);
        assert_eq!(aur_engine_init(1011, 1, 9 * 65_536, 0), status::OK);
        let seeds: Vec<AurSeed> = (0u8..20).map(|i| AurSeed { seed: [i; 32] }).collect();
        let mut out = vec![AurResult::default(); seeds.len()];
        // SAFETY: both buffers hold `seeds.len()` elements.
        let rc = unsafe { aur_engine_run_batch(seeds.as_ptr(), 20, out.as_mut_ptr()) };
        assert_eq!(rc, status::OK);
        for (s, r) in seeds.iter().zip(&out) {
            let mut o = Outcome::<CHECKPOINTS>::default();
            Atm11::run(&s.seed, &mut o).unwrap();
            assert_eq!(r.trace_digest, o.trace_digest());
        }
        // SAFETY: null pointers are refused before any access.
        assert_eq!(unsafe { aur_engine_run_batch(std::ptr::null(), 1, out.as_mut_ptr()) }, status::BAD_ARGUMENT);
        aur_engine_shutdown();
        // SAFETY: valid buffers; the engine is shut down.
        assert_eq!(unsafe { aur_engine_run_batch(seeds.as_ptr(), 1, out.as_mut_ptr()) }, status::NOT_INITIALISED);
    }
}
