// Statistics printed in f64 by the tests only; no float reaches the simulator.
#![allow(clippy::float_arithmetic, clippy::cast_precision_loss)]

extern crate std;

use std::println;

use super::*;

fn seed(i: u32) -> [u8; 32] {
    swanomaly_primitives::hash::tagged_hash_parts(
        swanomaly_primitives::tags::GOLDEN,
        &[&Swx04::TABLE_ID.to_le_bytes(), &Swx04::VERSION.to_le_bytes(), &i.to_le_bytes()],
    )
}

fn f(v: i64) -> f64 {
    v as f64 / 4_294_967_296.0
}

#[test]
fn drap_anchor_points() {
    // Known case (1): HAF 15/20/25/30 MHz at M1/M5/X1/X5; recovery 24.7/58.4 min at M1/X1.
    for (x, haf_mhz) in [(1i64, 15.0), (5, 20.0), (10, 25.0), (50, 30.0)] {
        let fl = flare(Fx64::ZERO, Fx64::from_int(i32::try_from(x).unwrap()));
        let h = f(haf(Fx64::from_raw(fl.l)).raw());
        println!("F = {x} × 1e-5: HAF {h:.3} MHz (TDD anchor {haf_mhz})");
        // The formula 10 log₁₀ F + 65 gives 15 and 25 at M1 and X1 exactly but 21.99 and 31.99 at
        // M5 and X5: the TDD's M5/X5 anchors (20, 30) do not follow from its own formula (README).
        if x == 1 || x == 10 {
            assert!((h - haf_mhz).abs() < 0.02, "HAF {h} vs {haf_mhz}");
        }
    }
    let m1 = flare(Fx64::ZERO, Fx64::ONE);
    let x1 = flare(Fx64::ZERO, Fx64::from_int(10));
    let top = flare(Fx64::ZERO, Fx64::from_int(239));
    println!(
        "M1: a {:.3} D {:.1} e {:.1}; X1: a {:.3} D {:.1} e {:.1}; Fmax: a {:.3} D {:.1} e {:.1}",
        f(m1.a),
        f(m1.d),
        f(m1.e),
        f(x1.a),
        f(x1.d),
        f(x1.e),
        f(top.a),
        f(top.d),
        f(top.e)
    );
    assert!((f(m1.d) - 24.7).abs() < 0.1 && (f(x1.d) - 58.4).abs() < 0.1);
    assert!((f(m1.a) - 0.209).abs() < 0.001 && (f(x1.a) - 0.353).abs() < 0.001 && (f(top.a) - 0.418).abs() < 0.001);
    assert!((f(top.e) - 78.5).abs() < 0.1);
}

#[test]
fn run_is_deterministic_bounded_and_checkpointed() {
    let (mut a, mut b, mut c) = (Outcome::default(), Outcome::default(), Outcome::default());
    Swx04::run(&seed(0), &mut a).unwrap();
    Swx04::run(&seed(0), &mut b).unwrap();
    Swx04::run(&seed(1), &mut c).unwrap();
    assert_eq!(a.trace_digest(), b.trace_digest());
    assert_ne!(a.trace_digest(), c.trace_digest());
    for o in [&a, &c] {
        assert!(o.checkpoints.iter().all(|cp| cp.as_bytes().len() == CHECKPOINT_BYTES));
        for (j, d) in o.descriptor.iter().enumerate() {
            let r = d.raw();
            if j < Swx04::DESCRIPTOR_LEN {
                assert!((-65_536..=65_536).contains(&r), "dimension {} out of range: {r}", j + 1);
            } else {
                assert_eq!(r, 0);
            }
        }
    }
    assert_eq!(run_stats(&seed(0)).unwrap()[0], a.extreme_s.raw());
    let mut w = Outcome::default();
    run_perturbed_with(&seed(0), 1, Fx64::ZERO, &mut w).unwrap();
    assert_eq!(w.trace_digest(), a.trace_digest());
    Swx04::run_perturbed(&seed(0), 1, &mut w).unwrap();
    assert_ne!(w.trace_digest(), a.trace_digest());
    assert_eq!(Swx04::run_perturbed(&seed(0), 9, &mut w), Err(SimError::Unsupported));
}

/// Known cases (2), (3) and the real-data check of TDD §12 over 2^16 windows: mean S 162 and
/// standard deviation 52; per-cycle counts above M5, X1, X10, X20 (331/151/7.5/1.0 predicted,
/// NOAA 350/175/8/< 1); the slope α recovered from the simulated fluxes.
#[test]
#[ignore = "known-case run, about a minute in release"]
fn window_statistics_known_case() {
    let n = 1u32 << 16;
    let (mut s1, mut s2, mut flares) = (0.0, 0.0, 0u64);
    let mut above = [0u64; 4];
    // Hill estimator below the cut-off: α − 1 = 1 / mean ln(F/Fmin) for F ≤ Fmax / 10 (rough).
    let mut ln_sum = 0.0;
    for i in 0..n {
        let s = swanomaly_primitives::hash::tagged_hash("swanomaly/swx-04/v1/validation", &i.to_le_bytes());
        let sum = simulate(&s, None, None, &mut |fl| {
            let l = f(fl.l);
            for (k, th) in [-4.30103, -4.0, -3.0, -2.69897].iter().enumerate() {
                if l >= *th {
                    above[k] += 1;
                }
            }
            ln_sum += (l + 5.0) * std::f64::consts::LN_10;
        })
        .unwrap();
        let v = f(sum.s);
        s1 += v;
        s2 += v * v;
        flares += u64::from(sum.flares);
    }
    let mean = s1 / f64::from(n);
    let sd = (s2 / f64::from(n) - mean * mean).sqrt();
    println!(
        "mean S {mean:.2} (TDD 162), sd {sd:.2} (TDD 52), mean flares {:.3} (15.93)",
        flares as f64 / f64::from(n)
    );
    // Per cycle: 2,000 flares ≥ M1, so count share × 2,000.
    let per_cycle = |k: usize| above[k] as f64 / flares as f64 * 2000.0;
    println!(
        "per cycle ≥ M5 {:.1}, ≥ X1 {:.1}, ≥ X10 {:.2}, ≥ X20 {:.2} (TDD 331/151/7.5/1.0; NOAA 350/175/8/<1)",
        per_cycle(0),
        per_cycle(1),
        per_cycle(2),
        per_cycle(3)
    );
    // Truncated Pareto of index b on [1, R]: E[ln x] = 1/b − R^−b ln R / (1 − R^−b). Solve for b
    // from the simulated mean by bisection: the recovered α = b + 1.
    let m = ln_sum / flares as f64;
    let r: f64 = 239.0;
    let e_ln = |b: f64| 1.0 / b - r.powf(-b) * r.ln() / (1.0 - r.powf(-b));
    let (mut lo, mut hi) = (0.5, 2.0);
    for _ in 0..100 {
        let mid = f64::midpoint(lo, hi);
        if e_ln(mid) > m {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    println!("mean ln(F/Fmin) {m:.4}; recovered α = {:.4} (Veronig et al. 2002: 2.11)", 1.0 + f64::midpoint(lo, hi));
}
