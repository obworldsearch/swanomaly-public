// Statistics printed in f64 by the tests only; no float reaches the simulator.
#![allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_midpoint,
    clippy::many_single_char_names
)]

extern crate std;

use std::println;
use std::vec::Vec;

use super::*;

fn seed(i: u32) -> [u8; 32] {
    swanomaly_primitives::hash::tagged_hash_parts(
        swanomaly_primitives::tags::GOLDEN,
        &[&Atm04::TABLE_ID.to_le_bytes(), &Atm04::VERSION.to_le_bytes(), &i.to_le_bytes()],
    )
}

fn f(v: i64) -> f64 {
    v as f64 / 4_294_967_296.0
}

#[test]
fn run_is_deterministic_bounded_and_checkpointed() {
    let (mut a, mut b, mut c) = (Outcome::default(), Outcome::default(), Outcome::default());
    // A seed whose genesis is accepted.
    let ok = (0..64).find(|i| !run_summary(&seed(*i)).unwrap().rejected).unwrap();
    Atm04::run(&seed(ok), &mut a).unwrap();
    Atm04::run(&seed(ok), &mut b).unwrap();
    Atm04::run(&seed(ok + 1), &mut c).unwrap();
    assert_eq!(a.trace_digest(), b.trace_digest());
    assert_ne!(a.trace_digest(), c.trace_digest());
    for cp in &a.checkpoints {
        assert_eq!(cp.as_bytes().len(), CHECKPOINT_BYTES);
    }
    for d in &a.descriptor[..DESCRIPTOR_LEN] {
        assert!(d.raw() >= -65_536 && d.raw() <= 65_536, "descriptor {d:?}");
    }
    let s = run_summary(&seed(ok)).unwrap();
    assert_eq!(a.extreme_s.raw(), s.s);
    // The intensity stays inside the model's ranges (TDD §8: V < 120 m/s) and below a few V_p.
    assert!(f(s.s) >= 12.0 && f(s.s) < 120.0 && f(s.s) < 1.5 * f(s.vp), "S = {} V_p = {}", f(s.s), f(s.vp));
}

/// Row 18: genesis is rejected above 12 m/s of shear; a rejected attempt has S = 0 and zero descriptors.
#[test]
fn a_rejected_genesis_gives_zero() {
    let r = (0..2_000).map(|i| (i, run_summary(&seed(i)).unwrap())).find(|(_, r)| r.rejected);
    let (i, r) = r.expect("some of 2,000 attempts start in shear above 12 m/s");
    assert_eq!((r.s, r.peak_step), (0, 0));
    let mut o = Outcome::default();
    Atm04::run(&seed(i), &mut o).unwrap();
    assert_eq!(o.extreme_s, Fx64::ZERO);
    assert!(o.descriptor.iter().all(|d| d.raw() == 0));
}

/// AI plan, stage 1: the state is complete. A run cut at any step and continued from a clone is
/// bit-identical to the uninterrupted run, and a zero-shift resume changes nothing.
#[test]
fn a_cloned_state_continues_bit_for_bit() {
    for i in 0..8 {
        let whole = simulate(&seed(i), None, None).unwrap();
        for cut in [0usize, 1, 7, 8, 360, 2_000, 5_375, 5_376] {
            let mut st = State::new(&seed(i), None);
            st.advance_to(cut, None).unwrap();
            assert_eq!(st.step(), cut);
            let copy = st.clone();
            let same = st.resume(&seed(99), Fx64::ZERO);
            assert_eq!(st.finish(None).unwrap(), whole, "seed {i}, cut {cut}");
            assert_eq!(copy.finish(None).unwrap(), whole, "seed {i}, cut {cut}, clone");
            assert_eq!(same.finish(None).unwrap(), whole, "seed {i}, cut {cut}, zero shift");
        }
    }
}

/// A resume with a shift keeps the past and changes the future (the wind phases).
#[test]
fn resuming_with_fresh_randomness_changes_the_future_only() {
    let ok = (0..64).find(|i| !run_summary(&seed(*i)).unwrap().rejected).unwrap();
    let mut st = State::new(&seed(ok), None);
    st.advance_to(1_000, None).unwrap();
    let whole = simulate(&seed(ok), None, None).unwrap();
    let mut differs = 0;
    for k in 300..308 {
        let r = st.resume(&seed(k), Fx64::from_ratio(1, 50));
        assert_eq!(
            (r.step(), r.v(), r.m(), r.running_s(), r.shear()),
            (1_000, st.v(), st.m(), st.running_s(), st.shear())
        );
        let end = r.clone().finish(None).unwrap();
        assert_eq!(r.finish(None).unwrap(), end, "a resume is deterministic");
        differs += u32::from(end != whole);
    }
    assert!(differs > 0, "fresh randomness never changed the future");
}

#[test]
fn robustness_variants_shift_the_wind_phases() {
    let ok = (0..64).find(|i| !run_summary(&seed(*i)).unwrap().rejected).unwrap();
    let mut base = Outcome::default();
    Atm04::run(&seed(ok), &mut base).unwrap();
    let mut shifted = Outcome::default();
    Atm04::run_perturbed(&seed(ok), 1, &mut shifted).unwrap();
    assert_ne!(base.trace_digest(), shifted.trace_digest());
    assert!(Atm04::run_perturbed(&seed(ok), 0, &mut shifted).is_err());
    assert!(Atm04::run_perturbed(&seed(ok), 9, &mut shifted).is_err());
}

/// Known behaviour of the model (TDD §2): a strong potential intensity and weak shear let V
/// approach a fraction of V_p; strong shear dries the core and the storm decays. Printed, with a loose bound.
#[test]
#[ignore = "statistics over 2^12 attempts"]
fn intensity_against_potential_intensity_and_shear() {
    let (mut n, mut sum_ratio, mut weak, mut weak_n, mut strong, mut strong_n) = (0u32, 0.0, 0.0, 0u32, 0.0, 0u32);
    for i in 0..(1u32 << 12) {
        let r = run_summary(&seed(i)).unwrap();
        if r.rejected {
            continue;
        }
        let ratio = f(r.s) / f(r.vp);
        n += 1;
        sum_ratio += ratio;
        let sh = f(r.shear_at_peak);
        if sh < 5.0 {
            weak += ratio;
            weak_n += 1;
        } else if sh > 9.0 {
            strong += ratio;
            strong_n += 1;
        }
    }
    println!(
        "accepted {n}; mean S/V_p {:.3}; shear at peak < 5: {:.3} ({weak_n}); > 9: {:.3} ({strong_n})",
        sum_ratio / f64::from(n),
        weak / f64::from(weak_n.max(1)),
        strong / f64::from(strong_n.max(1))
    );
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    let k = ((v.len() - 1) as f64 * q) as usize;
    v.select_nth_unstable_by(k, f64::total_cmp);
    v[k]
}

/// Protocol of row 19 (CALIBRATED), written before the result: the shear vector is
/// `(a_u X, a_v Y)` with X = F_u250 − F_u850 and Y = F_v250 − F_v850 (zero means). The quartiles scale
/// with the overall amplitude, so: bisect `r = a_v / a_u` in [0, 1] until Q3/Q1 of the shear magnitude equals
/// 11.0 / 4.5, then scale so that Q1 = 4.5 m/s. Samples: the 672 wind updates of 2^12 attempts. A fit
/// is accepted when both quartiles are within 0.05 m/s. (A zero-mean isotropic pair gives Q3/Q1 = 2.195,
/// below the target 2.444: only an anisotropic pair can reach it.)
/// `cargo test --release -p table-atm-04-v1 -- --ignored --nocapture shear_fit`
#[test]
#[ignore = "about a minute in release"]
fn shear_fit() {
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for i in 0..(1u32 << 12) {
        let st = State::new(&seed(i), None);
        for j in 0..(STEPS / WIND_EVERY) {
            let (x, y) = shear_components(&st.env.phase, j, Fx64::ONE, Fx64::ONE);
            xs.push(f(x.raw()));
            ys.push(f(y.raw()));
        }
    }
    let quartiles = |r: f64| {
        let mut m: Vec<f64> = xs.iter().zip(&ys).map(|(x, y)| (x * x + r * r * y * y).sqrt()).collect();
        (quantile(&mut m, 0.25), quantile(&mut m, 0.75))
    };
    let target = 11.0 / 4.5;
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let (q1_0, q3_0) = quartiles(0.0);
    let (q1_1, q3_1) = quartiles(1.0);
    println!("ratio Q3/Q1: r = 0: {:.3}; r = 1: {:.3}; target {target:.3}", q3_0 / q1_0, q3_1 / q1_1);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        let (q1, q3) = quartiles(mid);
        if q3 / q1 > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let r = (lo + hi) / 2.0;
    let (q1, q3) = quartiles(r);
    let a = 4.5 / q1;
    println!(
        "r = {r:.5}; a_u = {a:.5} m/s (raw {}), a_v = {:.5} m/s (raw {}); quartiles {:.4} {:.4}; target 4.5 11.0",
        (a * 4_294_967_296.0).round(),
        a * r,
        (a * r * 4_294_967_296.0).round(),
        a * q1,
        a * q3
    );
}

/// Measures the descriptor normalisations of `frozen.rs`: mean and standard deviation of ½ S² and of the
/// largest 24 h increase of V over the accepted attempts of the 2^16 golden seeds.
#[test]
#[ignore = "several minutes in release"]
fn descriptor_constants() {
    let (mut n, mut q1, mut q2, mut r1, mut r2) = (0u64, 0.0, 0.0, 0.0, 0.0);
    for i in 0..(1u32 << 16) {
        let r = run_summary(&seed(i)).unwrap();
        if r.rejected {
            continue;
        }
        let q = f(r.s) * f(r.s) / 2.0;
        let rate = f(r.max_rate);
        n += 1;
        q1 += q;
        q2 += q * q;
        r1 += rate;
        r2 += rate * rate;
    }
    let nf = n as f64;
    let (mq, mr) = (q1 / nf, r1 / nf);
    let (sq, sr) = ((q2 / nf - mq * mq).sqrt(), (r2 / nf - mr * mr).sqrt());
    println!(
        "accepted {n}; MU_Q {:.4} (raw {}) S_Q {:.4} (raw {}); MU_R {:.4} (raw {}) S_R {:.4} (raw {})",
        mq,
        (mq * 4_294_967_296.0).round(),
        sq,
        (sq * 4_294_967_296.0).round(),
        mr,
        (mr * 4_294_967_296.0).round(),
        sr,
        (sr * 4_294_967_296.0).round()
    );
}
