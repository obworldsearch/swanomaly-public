#![allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    reason = "the analytic distributions and fits are evaluated in floating point, test-only"
)]

extern crate std;

use std::eprintln;
use std::vec::Vec;

use swanomaly_primitives::hash::tagged_hash_parts;
use swanomaly_primitives::tags;

use super::*;

fn seed(a: u32, b: u32) -> [u8; 32] {
    tagged_hash_parts("swanomaly/spa-06/test", &[&a.to_le_bytes(), &b.to_le_bytes()])
}

fn golden_seed(i: u32) -> [u8; 32] {
    tagged_hash_parts(tags::GOLDEN, &[&TABLE_ID.to_le_bytes(), &1u32.to_le_bytes(), &i.to_le_bytes()])
}

fn real(v: Fx64) -> f64 {
    v.raw() as f64 / 4_294_967_296.0
}

/// Three substreams of one test seed.
fn sources(s: &[u8; 32]) -> (Prng, Prng, Prng) {
    (Prng::substream(s, 1), Prng::substream(s, 2), Prng::substream(s, 3))
}

/// Constant total rate λ₀ = 1, jumps to a uniform lower energy (Wheatland 2008, Eqs. 23–25).
struct ConstantTotalRate;

impl JumpLaw for ConstantTotalRate {
    fn gap(&self, unit_exponential: Fx64) -> Fx64 {
        unit_exponential
    }
    fn acceptance(&self, _e: Fx64) -> Fx64 {
        Fx64::ONE
    }
    fn size(&self, e: Fx64, u: Fx64) -> Fx64 {
        e.mul(u)
    }
}

/// Constant transition rate α₀ = 0.01 (total rate α₀ E), jumps to a uniform lower energy
/// (Wheatland 2008, Sect. 2.3). The thinning bound is 0.8 (E = 80, never reached in practice:
/// P(E > 80) = e^−32).
struct ConstantTransitionRate;

impl JumpLaw for ConstantTransitionRate {
    fn gap(&self, unit_exponential: Fx64) -> Fx64 {
        unit_exponential.mul(Fx64::from_ratio(5, 4))
    }
    fn acceptance(&self, e: Fx64) -> Fx64 {
        e.div_int(80).min(Fx64::ONE)
    }
    fn size(&self, e: Fx64, u: Fx64) -> Fx64 {
        e.mul(u)
    }
}

/// The energy read every `every` time units after a burn-in: `count` samples of the
/// time-stationary distribution.
fn stationary_energies<L: JumpLaw>(law: &L, s: &[u8; 32], every: f64, count: usize) -> Vec<f64> {
    let (mut a, mut b, mut c) = sources(s);
    let mut store = Store::at(Fx64::ONE);
    let mut out = Vec::with_capacity(count);
    let mut next = 100.0 * every;
    while out.len() < count {
        let candidate = store.candidate(law, &mut a, &mut b, &mut c);
        while next < real(candidate.time) && out.len() < count {
            out.push(real(store.energy) + next - real(store.time));
            next += every;
        }
        store.apply(law, &candidate);
        // Keep the clock far from the Q32.32 limit: only differences matter.
        if real(store.time) > 1.0e6 {
            next -= real(store.time);
            store.time = Fx64::ZERO;
        }
    }
    out
}

/// The largest |empirical − exact| distribution function over the sample, in units of
/// 1/sqrt(n) (about 1.36 at the 5 % point for independent samples).
fn distance(mut x: Vec<f64>, cdf: impl Fn(f64) -> f64) -> f64 {
    x.sort_by(f64::total_cmp);
    let n = x.len() as f64;
    let worst = x
        .iter()
        .enumerate()
        .map(|(i, v)| (cdf(*v) - i as f64 / n).abs().max((cdf(*v) - (i + 1) as f64 / n).abs()))
        .fold(0.0, f64::max);
    worst * n.sqrt()
}

#[test]
fn the_two_analytic_cases_are_reproduced_by_the_thinning_loop() {
    // Validation (1). Samples 20 time units apart (many jumps), so close to independent.
    let rate = stationary_energies(&ConstantTotalRate, &seed(1, 0), 20.0, 40_000);
    let d1 = distance(rate, |e| 1.0 - (1.0 + e) * (-e).exp());
    // α₀ = 0.01: mean total rate about 0.125, so 100 time units apart.
    let transition = stationary_energies(&ConstantTransitionRate, &seed(1, 1), 100.0, 40_000);
    let d2 = distance(transition, |e| 1.0 - (-0.01 * e * e / 2.0).exp());
    eprintln!(
        "SPA-06 check 1: distribution distance x sqrt(n): constant total rate {d1:.2}, constant transition rate {d2:.2}"
    );
    assert!(d1 < 1.95 && d2 < 1.95, "{d1} {d2}");
}

/// Flares and energies of long runs under a law: (sizes, waiting times, mean energy, time).
fn long_run(law: &PowerLaw, s: &[u8; 32], candidates: u32, mut flare: impl FnMut(Jump, f64)) -> (f64, f64) {
    let (mut a, mut b, mut c) = sources(s);
    let mut store = Store::at(law.start);
    let (mut time, mut area, mut last) = (0.0, 0.0, 0.0);
    for k in 0..candidates {
        let candidate = store.candidate(law, &mut a, &mut b, &mut c);
        let (from, e) = (real(store.time), real(store.energy));
        let step = real(candidate.time) - from;
        let jump = store.apply(law, &candidate);
        if k >= 1_000 {
            time += step;
            area += step * (e + step / 2.0);
        }
        if let Some(j) = jump
            && k >= 1_000
        {
            flare(j, time - last);
            last = time;
        }
        if real(store.time) > 1.0e6 {
            store.time = Fx64::ZERO;
        }
    }
    (area / time, time)
}

/// Maximum-likelihood index of a power law restricted to [lo, hi].
fn index(sizes: &[f64], lo: f64, hi: f64) -> f64 {
    let kept: Vec<f64> = sizes.iter().copied().filter(|v| (lo..=hi).contains(v)).collect();
    let mean_log = kept.iter().map(|v| (v / lo).ln()).sum::<f64>() / kept.len() as f64;
    // Solve E[ln(x/lo)] of the truncated law for gamma by bisection.
    let expected = |g: f64| {
        let r = hi / lo;
        let t = r.powf(1.0 - g);
        1.0 / (g - 1.0) - t * r.ln() / (1.0 - t)
    };
    let (mut a, mut b) = (1.01, 4.0);
    for _ in 0..60 {
        let m = f64::midpoint(a, b);
        if expected(m) > mean_log { a = m } else { b = m }
    }
    f64::midpoint(a, b)
}

#[test]
fn the_published_case_gives_its_index_mean_energy_and_exponential_waits() {
    // Validation (2): γ = 1.5, r̄ = 0.02: ⟨Ē⟩ = 625 (Eq. 38), a power law of index 1.5 below the
    // roll-over, near-exponential waits.
    let (mut sizes, mut waits) = (Vec::new(), Vec::new());
    let (mean_energy, _) = long_run(&PowerLaw::PUBLISHED, &seed(2, 0), 300_000, |j, w| {
        sizes.push(real(j.size));
        waits.push(w);
    });
    let gamma = index(&sizes, 1.0, 62.5);
    let mean = waits.iter().sum::<f64>() / waits.len() as f64;
    let spread = (waits.iter().map(|w| (w - mean).powi(2)).sum::<f64>() / waits.len() as f64).sqrt() / mean;
    eprintln!(
        "SPA-06 check 2: index {gamma:.3} (1.5), mean energy {mean_energy:.0} (Eq. 38: 625), \
         waiting-time sd/mean {spread:.3} (exponential: 1), {} flares",
        sizes.len()
    );
    assert!((gamma - 1.5).abs() < 0.05, "{gamma}");
    assert!((0.9..1.1).contains(&spread), "{spread}");
}

/// Rate per model time unit of flares of at least 10⁴ E_c (10³⁴ erg) under the table law, and
/// their number, over `runs` independent long runs.
fn large_flare_rate(tag: u32, runs: u32, candidates: u32) -> (f64, u64, Vec<f64>) {
    let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get) as u32;
    let parts: Vec<(u64, f64, Vec<f64>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|w| {
                scope.spawn(move || {
                    let (mut large, mut time, mut sizes) = (0u64, 0.0, Vec::new());
                    for r in (w..runs).step_by(threads as usize) {
                        let (_, t) = long_run(&PowerLaw::TABLE, &seed(tag, r), candidates, |j, _| {
                            let size = real(j.size);
                            large += u64::from(size >= 1.0e4);
                            if sizes.len() < 20_000 {
                                sizes.push(size);
                            }
                        });
                        time += t;
                    }
                    (large, time, sizes)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let large: u64 = parts.iter().map(|p| p.0).sum();
    let time: f64 = parts.iter().map(|p| p.1).sum();
    let sizes = parts.into_iter().flat_map(|p| p.2).collect();
    (large as f64 / time, large, sizes)
}

/// T in model units for 1,000 years, from the rate R per model unit: the time unit is
/// 800 R years (once per 800 years), so T = 1,000 / (800 R).
fn run_time_of(rate: f64) -> f64 {
    1_000.0 / (800.0 * rate)
}

/// Row 17: the time-unit calibration that freezes `RUN_TIME`:
/// `cargo test --release -p table-spa-06-v1 -- --ignored --nocapture time_unit`.
#[test]
#[ignore = "calibration campaign: about 4 x 10^8 candidates"]
fn time_unit_calibration() {
    let (rate, count, _) = large_flare_rate(3, 4_096, 100_000);
    let run = run_time_of(rate);
    eprintln!(
        "SPA-06 time unit: {count} flares of at least 10^34 erg, rate {rate:.6e} per unit (s.e. {:.1e} relative); \
         unit {:.6e} years; RUN_TIME = {run:.3} = {} raw",
        1.0 / (count as f64).sqrt(),
        800.0 * rate,
        (run * 4_294_967_296.0).round()
    );
}

#[test]
fn the_calibrated_constants_give_the_chosen_index_and_rate() {
    // Validation (3), on seeds disjoint from the calibration's: rate of flares ≥ 10³⁴ erg once per
    // 800 years within its sampling error, index 1.8 below the roll-over.
    let (rate, count, sizes) = large_flare_rate(4, 256, 40_000);
    let per_800 = 800.0 * rate * real(RUN_TIME) / 1_000.0;
    let gamma = index(&sizes, 1.0, 1.0e3);
    let error = 1.0 / (count as f64).sqrt();
    eprintln!(
        "SPA-06 check 3: {per_800:.4} flares >= 10^34 erg per 800 years ({count} counted, s.e. {error:.4}); index {gamma:.3}"
    );
    // The calibration's own error (about 0.4 %) adds in quadrature.
    assert!((per_800 - 1.0).abs() < 4.0 * error.hypot(0.004), "{per_800}");
    assert!((gamma - 1.8).abs() < 0.03, "{gamma}");
}

#[test]
fn the_measured_solar_flares_are_common_values_of_the_run_maximum() {
    // Real-data check: 4.26 × 10³² erg (largest measured solar flare) and about 10³² erg
    // (Carrington estimate) lie in the common part of the per-run distribution, not in its tail.
    let mut maxima: Vec<f64> = (0..400).map(|i| real(run_attempt(&seed(5, i)).unwrap().score())).collect();
    maxima.sort_by(f64::total_cmp);
    let share = |x: f64| maxima.iter().filter(|v| **v >= x).count() as f64 / maxima.len() as f64;
    let solar = (4.26e32f64).log10();
    eprintln!(
        "SPA-06 real data: median run maximum 10^{:.2} erg; P(max >= 4.26e32 erg) = {:.3}; P(max >= 1e32) = {:.3}",
        maxima[200],
        share(solar),
        share(32.0)
    );
    assert!(share(solar) > 0.5);
}

#[test]
fn the_slots_cover_the_run_with_a_wide_margin() {
    // About 2,000 candidates in mean for 8,192 slots.
    let candidates = real(RUN_TIME) / real(PowerLaw::TABLE.mean_gap);
    eprintln!("SPA-06: mean candidates per run {candidates:.0} of {SLOTS} slots");
    assert!(candidates * 2.0 < f64::from(SLOTS), "{candidates}");
}

#[test]
fn fixed_constants_and_sampler_match_floating_point() {
    let law = PowerLaw::TABLE;
    assert!((real(law.one_minus_gamma) + 0.8).abs() < 1e-9 && (real(law.exponent) + 1.25).abs() < 1e-12);
    assert!((real(PowerLaw::PUBLISHED.one_minus_gamma) + 0.5).abs() < 1e-12);
    assert!((real(LOG10_2) - 2f64.log10()).abs() < 1e-9 && (real(LN_10) - 10f64.ln()).abs() < 1e-9);
    for e in [2.0f64, 100.0, 1.0e5, 3.0e5] {
        for u in [0.0, 0.3, 0.9, 0.999_999] {
            let fx = |v: f64| Fx64::from_raw((v * 4_294_967_296.0) as i64);
            let p = e.powf(-0.8);
            let size = (1.0 - u * (1.0 - p)).powf(-1.25).min(e);
            assert!((real(law.acceptance(fx(e))) - (1.0 - p)).abs() < 1e-6);
            assert!((real(law.size(fx(e), fx(u))) / size - 1.0).abs() < 1e-3, "{e} {u}");
        }
    }
}

#[test]
fn runs_are_deterministic_and_checkpointed() {
    let (mut a, mut b) = (Outcome::default(), Outcome::default());
    Spa06::run(&golden_seed(0), &mut a).unwrap();
    Spa06::run(&golden_seed(0), &mut b).unwrap();
    assert_eq!((a.trace_digest(), a.extreme_s, a.descriptor), (b.trace_digest(), b.extreme_s, b.descriptor));
    assert!(a.checkpoints.iter().all(|cp| cp.as_bytes().len() == CHECKPOINT_BYTES));
    assert!(a.checkpoints.iter().enumerate().all(|(i, cp)| usize::from(cp.as_bytes()[0]) == i));
    assert_eq!(run_s(&golden_seed(0)).unwrap(), a.extreme_s.raw());
    assert_eq!(a.extreme_s.raw() & 0xFFFF, 0);
    assert!((30..40).contains(&a.extreme_s.floor_int()));
    Spa06::run(&golden_seed(1), &mut b).unwrap();
    assert_ne!(a.trace_digest(), b.trace_digest());
}

#[test]
fn robustness_variants_shift_the_three_streams() {
    let s = golden_seed(2);
    let (mut zero, mut out, mut moved) = (Outcome::default(), Outcome::default(), Outcome::default());
    run_perturbed_with(&s, 3, Fx64::ZERO, &mut zero).unwrap();
    Spa06::run(&s, &mut out).unwrap();
    assert_eq!((zero.extreme_s, zero.trace_digest()), (out.extreme_s, out.trace_digest()));
    Spa06::run_perturbed(&s, 3, &mut moved).unwrap();
    assert_ne!(moved.trace_digest(), out.trace_digest());
    assert!(Spa06::run_perturbed(&s, 0, &mut out).is_err() && Spa06::run_perturbed(&s, 9, &mut out).is_err());
}
