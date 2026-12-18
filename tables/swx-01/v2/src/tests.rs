// Statistics printed in f64 by the tests only; no float reaches the simulator.
#![allow(clippy::float_arithmetic, clippy::cast_precision_loss, clippy::many_single_char_names)]

extern crate std;

use std::println;
use std::vec::Vec;

use super::*;

fn seed(i: u32) -> [u8; 32] {
    swanomaly_primitives::hash::tagged_hash_parts(
        swanomaly_primitives::tags::GOLDEN,
        &[&Swx01::TABLE_ID.to_le_bytes(), &Swx01::VERSION.to_le_bytes(), &i.to_le_bytes()],
    )
}

fn f(v: i64) -> f64 {
    v as f64 / 4_294_967_296.0
}

#[test]
fn the_j0_table_is_the_bessel_function() {
    // J0(0) = 1; J0 is decreasing to its first zero at 2.4048, which the last entry (x = 2.405) just passes.
    assert_eq!(j0::J0_TABLE[0], 1 << 32);
    assert!(j0::J0_TABLE.windows(2).all(|w| w[1] <= w[0]));
    assert!((f(j0::J0_TABLE[512]) - 0.669_9).abs() < 1e-3, "J0(1.2025) = {}", f(j0::J0_TABLE[512]));
    assert!(f(j0::J0_TABLE[1_024]).abs() < 2e-4);
    // The profile is never negative and equals 1 at the centre.
    assert_eq!(j0_profile(Fx64::ZERO), Fx64::ONE);
    assert!(j0_profile(Fx64::ONE) >= Fx64::ZERO);
}

#[test]
fn v2_uses_the_obrien_mcpherron_core_by_default() {
    assert_eq!(Core::default(), Core::ObrienMcpherron);
    // Constant Ey = 3.76 mV/m: the fixed point is -4.4 (Ey - 0.49) tau, tau = 2.40 exp(9.74 / (4.69 + Ey)) = 7.60 h, so about -109.3 nT.
    let ey = Fx64::from_int(400).mul(Fx64::from_ratio(94, 10)).div_int(1_000);
    let mut d = Fx64::ZERO;
    for _ in 0..400 {
        d = dst_step_core(Core::default(), d, ey);
    }
    let tau = 2.40 * (9.74_f64 / (4.69 + 3.76)).exp();
    let exact = -4.4 * (3.76 - 0.49) * tau;
    assert!((f(d.raw()) - exact).abs() < 0.05, "steady state {} against {exact}", f(d.raw()));
    // Below the threshold nothing is injected: the index relaxes with 1 - 1/tau per hour.
    assert!(dst_step_om(Fx64::from_int(-100), Fx64::from_ratio(1, 4)) > Fx64::from_int(-100));
    // The default run is the O'Brien-McPherron run, not the Burton one (the two differ on the same seed).
    let s = seed(7);
    let om = simulate_with_core(&s, None, None, SIGMA_V_RAW, Core::ObrienMcpherron).expect("run").s;
    let burton = simulate_with_core(&s, None, None, SIGMA_V_RAW, Core::Burton).expect("run").s;
    assert_eq!(simulate(&s, None, None).expect("run").s, om);
    assert_ne!(om, burton);
}

#[test]
fn single_icme_steady_state_is_the_burton_value() {
    // TDD §5 check and §2: constant Ey = 3.76 mV/m (|Bz| 9.4 nT, 400 km/s) tends to
    // d (Ey − Ec) τ = −41.6 (3.76 − 0.5) = −135.6 nT.
    let ey = Fx64::from_int(400).mul(Fx64::from_ratio(94, 10)).div_int(1_000);
    let mut d = Fx64::ZERO;
    for _ in 0..400 {
        d = dst_step(d, ey);
    }
    // The fixed point of the TDD §3 map is exactly dΔt (Ey − Ec) / (aΔt) = −5.4 (Ey − Ec) / 0.1296
    // = −41.667 (Ey − Ec); the TDD §2 prints the continuous value d τ = −41.6 with τ rounded to
    // 7.7 h, 0.16 % smaller in size (README, point for the reviewer).
    let exact = -5.4 / 0.1296 * (3.76 - 0.5);
    println!(
        "steady state {:.3} nT (discrete fixed point {:.3}; TDD §2 prints {:.3})",
        f(d.raw()),
        exact,
        -41.6 * 3.26
    );
    assert!((f(d.raw()) - exact).abs() < 0.01);
    assert!((f(d.raw()) + 41.6 * 3.26).abs() < 0.5);
    // Below the threshold Ec nothing is injected and the index relaxes with 0.8704 per hour.
    let relaxed = dst_step(Fx64::from_int(-100), Fx64::from_ratio(1, 4));
    assert_eq!(relaxed, Fx64::from_int(-100).mul(Fx64::from_ratio(8_704, 10_000)));
}

#[test]
fn run_is_deterministic_bounded_and_checkpointed() {
    let (mut a, mut b, mut c) = (Outcome::default(), Outcome::default(), Outcome::default());
    Swx01::run(&seed(0), &mut a).unwrap();
    Swx01::run(&seed(0), &mut b).unwrap();
    Swx01::run(&seed(1), &mut c).unwrap();
    assert_eq!(a.trace_digest(), b.trace_digest());
    assert_ne!(a.trace_digest(), c.trace_digest());
    for i in 0..64 {
        let s = run_summary(&seed(i)).unwrap();
        assert!(s.s >= 0 && s.icmes <= 64);
        let mut o = Outcome::default();
        Swx01::run(&seed(i), &mut o).unwrap();
        assert_eq!(o.extreme_s.raw(), s.s);
        for d in &o.descriptor[..DESCRIPTOR_LEN] {
            assert!(d.raw() >= -65_536 && d.raw() <= 65_536, "descriptor {d:?}");
        }
        // Checkpoint 63 holds the final minimum and the hour of the minimum.
        let last = o.checkpoints[63].as_bytes();
        assert_eq!(last.len(), CHECKPOINT_BYTES);
    }
}

#[test]
fn robustness_variants_shift_the_inputs() {
    let mut base = Outcome::default();
    Swx01::run(&seed(3), &mut base).unwrap();
    let mut shifted = Outcome::default();
    Swx01::run_perturbed(&seed(3), 1, &mut shifted).unwrap();
    // A shift of order 10^-2 of the uniforms moves the draws.
    let mut moved = Outcome::default();
    run_perturbed_with(&seed(3), 1, Fx64::from_ratio(1, 100), &mut moved).unwrap();
    assert_ne!(base.extreme_s, moved.extreme_s);
    assert!(Swx01::run_perturbed(&seed(3), 0, &mut shifted).is_err());
    assert!(Swx01::run_perturbed(&seed(3), 9, &mut shifted).is_err());
}

/// Known case (TDD §12, validation 3 and 2) and the arrival law: run with
/// `cargo test --release -p table-swx-01-v2 -- --ignored --nocapture`.
#[test]
#[ignore = "statistics over 2^14 windows"]
fn windows_reproduce_the_published_arrival_and_storm_statistics() {
    const N: u32 = 1 << 14;
    let (mut icmes, mut storms, mut severe, mut main, mut rec, mut min_gt_100) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    for i in 0..N {
        let r = run_summary(&seed(i)).unwrap();
        icmes += u64::from(r.icmes);
        storms += u64::from(r.storms);
        severe += u64::from(r.severe);
        main += u64::from(r.main_hours);
        rec += u64::from(r.recovery_hours);
        min_gt_100 += u64::from(f(r.s) >= 100.0);
    }
    let n = f64::from(N);
    println!("ICMEs per window {:.3} (TDD 15.33)", icmes as f64 / n);
    println!("storms (<= -100 nT) per window {:.3}", storms as f64 / n);
    println!("share severe or great among storms {:.4} (target 0.205)", severe as f64 / storms as f64);
    println!("mean main phase {:.1} h (cycle 23: 19 h)", main as f64 / storms as f64);
    println!("mean recovery {:.1} h (cycle 23: 135 h)", rec as f64 / storms as f64);
    println!("windows with S >= 100 nT: {:.4}", min_gt_100 as f64 / n);
    assert!((icmes as f64 / n - 15.33).abs() < 0.15);
}

/// The σ_V protocol of README.md, run as written: bisection of σ_V in [0.05, 1.50] over the 2^16
/// golden seeds, 24 steps, share of severe-or-greater storms among storms <= −100 nT against 0.205.
/// `cargo test --release -p table-swx-01-v2 -- --ignored --nocapture sigma_v_protocol`
#[test]
#[ignore = "about 6 minutes in release"]
fn sigma_v_protocol() {
    fn share(sigma_raw: i64) -> (f64, u64) {
        let (mut storms, mut severe) = (0u64, 0u64);
        for i in 0..(1u32 << 16) {
            let r = simulate_with_sigma(&seed(i), None, None, sigma_raw).unwrap();
            storms += u64::from(r.storms);
            severe += u64::from(r.severe);
        }
        (severe as f64 / storms as f64, storms)
    }
    // Step 3 of an internal working paper: the share on a fixed grid first. The bisection is run only if the grid is non-decreasing
    // within two standard errors of the share (about 0.004 at 2^16 windows); otherwise the run stops and reports the grid.
    let grid = [5, 15, 30, 50, 78, 110, 150];
    let shares: Vec<f64> = grid
        .iter()
        .map(|&g| {
            let (sh, n) = share(Fx64::from_ratio(g, 100).raw());
            println!("grid sigma_V = {:.2}: share {sh:.4} ({n} storms)", g as f64 / 100.0);
            sh
        })
        .collect();
    if shares.windows(2).any(|w| w[1] < w[0] - 0.004) {
        println!("NOT MONOTONE: the bisection is not valid, stop and report the grid");
        return;
    }
    let (mut lo, mut hi) = (Fx64::from_ratio(5, 100).raw(), Fx64::from_ratio(150, 100).raw());
    let (s_lo, s_hi) = (shares[0], shares[shares.len() - 1]);
    println!("share at sigma_V = 0.05: {s_lo:.4}; at 1.50: {s_hi:.4}; target 0.205");
    if s_lo > 0.205 + 0.005 {
        println!(
            "TARGET NOT REACHABLE: the share at sigma_V = 0.05 already exceeds the target by more than 0.005; nothing is changed to force it"
        );
        return;
    }
    let mut best = (f64::MAX, lo, 0.0);
    for step in 0..24 {
        let mid = lo + (hi - lo) / 2;
        let (sh, n) = share(mid);
        println!("step {step}: sigma_V = {:.5} share {sh:.4} ({n} storms)", f(mid));
        if (sh - 0.205).abs() < best.0 {
            best = ((sh - 0.205).abs(), mid, sh);
        }
        if sh < 0.205 { lo = mid } else { hi = mid }
    }
    println!("nearest: sigma_V = {:.6} (raw {}) share {:.4}, distance {:.4}", f(best.1), best.1, best.2, best.0);
}

/// AI plan, stage 1: the state is complete. A run cut at any hour and continued from a clone is
/// bit-identical to the uninterrupted run.
#[test]
fn a_cloned_state_continues_bit_for_bit() {
    for i in 0..24 {
        let whole = simulate(&seed(i), None, None).unwrap();
        for cut in [0usize, 1, 700, 4_096, 8_191, 8_192] {
            let mut st = State::new(&seed(i), None, SIGMA_V_RAW).unwrap();
            st.advance_to(cut, None).unwrap();
            assert_eq!(st.hour(), cut);
            let copy = st.clone();
            assert_eq!(st.finish(None).unwrap(), whole, "seed {i}, cut {cut}");
            assert_eq!(copy.finish(None).unwrap(), whole, "seed {i}, cut {cut}, clone");
        }
    }
}

/// A resumed state keeps its past and redraws only the future.
#[test]
fn resuming_with_fresh_randomness_changes_only_the_future() {
    let (a, b) = (seed(5), seed(6));
    // At hour 0 a resume is a new attempt of the fresh seed.
    let st0 = State::new(&a, None, SIGMA_V_RAW).unwrap();
    assert_eq!(st0.resume(&b).unwrap().finish(None).unwrap(), simulate(&b, None, None).unwrap());
    // Mid-run: the past (index now, deepest index so far) is unchanged, the final result is a valid
    // attempt, and at least one of several fresh seeds changes it.
    let mut st = State::new(&a, None, SIGMA_V_RAW).unwrap();
    st.advance_to(3_000, None).unwrap();
    let whole = simulate(&a, None, None).unwrap();
    let mut differs = 0;
    for k in 100..116 {
        let r = st.resume(&seed(k)).unwrap();
        assert_eq!((r.dst(), r.running_min(), r.hour()), (st.dst(), st.running_min(), 3_000));
        let end = r.clone().finish(None).unwrap();
        assert!(end.s >= -st.running_min().raw() && end.icmes <= 64);
        assert_eq!(r.finish(None).unwrap(), end, "a resume is deterministic");
        differs += u32::from(end != whole);
    }
    assert!(differs > 0, "fresh randomness never changed the future");
    // At the end of the window there is no future left: a resume changes nothing.
    let mut done = State::new(&a, None, SIGMA_V_RAW).unwrap();
    done.advance_to(HOURS, None).unwrap();
    assert_eq!(done.resume(&b).unwrap().finish(None).unwrap(), whole);
}
