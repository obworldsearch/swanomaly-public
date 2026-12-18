// Statistics printed in f64 by the tests only; no float reaches the simulator.
#![allow(clippy::float_arithmetic, clippy::cast_precision_loss, clippy::many_single_char_names)]

extern crate std;

use std::println;
use std::vec::Vec;

use super::*;

fn seed(i: u32) -> [u8; 32] {
    swanomaly_primitives::hash::tagged_hash_parts(
        swanomaly_primitives::tags::GOLDEN,
        &[&Fin01::TABLE_ID.to_le_bytes(), &Fin01::VERSION.to_le_bytes(), &i.to_le_bytes()],
    )
}

fn q(v: i64) -> f64 {
    v as f64 / 4_294_967_296.0
}

#[test]
fn the_share_is_a_logistic_and_the_initial_state_is_the_derived_one() {
    assert_eq!(share_f(Fx64::ZERO), Fx64::from_ratio(1, 2));
    assert!(share_f(Fx64::from_int(30)) > Fx64::from_ratio(99_999_999, 100_000_000));
    assert!(share_f(Fx64::from_int(-30)) < Fx64::from_ratio(1, 1_000_000));
    // Row 16: n^f_0 = 1 / (1 + e^(−α₀)) with α₀ = −0.327: 0.4190.
    assert!((q(Core::new().nf) - 1.0 / (1.0 + 0.327f64.exp())).abs() < 1e-6);
}

#[test]
fn the_noise_is_a_scale_mixture_with_the_variance_of_v1() {
    // Constants of the TDD: p = 0.02 on a 32-bit word, k = 3, s = 1 / sqrt(1 - p + p k^2) = 1 / sqrt(1.16).
    assert_eq!(MIX_THRESHOLD, (0.02_f64 * 4_294_967_296.0).round() as u32);
    assert_eq!(MIX_SCALE.raw(), (4_294_967_296.0_f64 / 1.16_f64.sqrt()).round() as i64);
    // A choice word below the threshold triples the draw, one at or above leaves it (times s).
    let z = Fx64::from_ratio(3, 2);
    assert_eq!(mixed(z, MIX_THRESHOLD - 1), z.mul(MIX_SCALE).mul_int(3));
    assert_eq!(mixed(z, MIX_THRESHOLD), z.mul(MIX_SCALE));
    // Over many days: variance about 1 (as v1) and kurtosis about 3 (1 - p + p k^4) / (1 - p + p k^2)^2 = 5.80 (a plain normal has 3).
    let mut noise = Noise::new(Prng::substream(&seed(11), 1), Prng::substream(&seed(11), 2));
    let n = 200_000usize;
    let (mut m2, mut m4, mut big) = (0.0_f64, 0.0_f64, 0usize);
    for _ in 0..n {
        let (zf, zc) = noise.day();
        for z in [q(zf.raw()), q(zc.raw())] {
            m2 += z * z;
            m4 += z * z * z * z;
            big += usize::from(z.abs() > 4.5);
        }
    }
    let draws = (2 * n) as f64;
    let (var, kurt) = (m2 / draws, (m4 / draws) / (m2 / draws).powi(2));
    assert!((var - 1.0).abs() < 0.03, "variance {var}");
    assert!((kurt - 5.80).abs() < 0.8, "kurtosis {kurt}");
    // The rare draws reach far into the tail: a plain normal passes 4.5 sigma about 7 times in a million.
    assert!(big as f64 / draws > 1e-4, "tail share {}", big as f64 / draws);
}

#[test]
fn run_is_deterministic_bounded_and_checkpointed() {
    let (mut a, mut b, mut c) = (Outcome::default(), Outcome::default(), Outcome::default());
    Fin01::run(&seed(0), &mut a).unwrap();
    Fin01::run(&seed(0), &mut b).unwrap();
    Fin01::run(&seed(1), &mut c).unwrap();
    assert_eq!(a.trace_digest(), b.trace_digest());
    assert_ne!(a.trace_digest(), c.trace_digest());
    for i in 0..64 {
        let s = run_summary(&seed(i)).unwrap();
        assert!(q(s.s) > 0.0 && q(s.s) < 100.0, "S {}", q(s.s));
        assert!(s.crash_day < 256 && s.recovery <= 256 && s.drawdown >= 0);
        let mut o = Outcome::default();
        Fin01::run(&seed(i), &mut o).unwrap();
        assert_eq!(o.extreme_s.raw(), s.s);
        for d in &o.descriptor[..DESCRIPTOR_LEN] {
            assert!(d.raw() >= -65_536 && d.raw() <= 65_536, "descriptor {d:?}");
        }
        assert_eq!(o.checkpoints[0].as_bytes().len(), CHECKPOINT_BYTES);
        // The last checkpoint holds the final day (767) and the running minimum return, which is −S.
        let last = o.checkpoints[63].as_bytes();
        assert_eq!(u16::from_le_bytes([last[0], last[1]]), 767);
        assert_eq!(i64::from_le_bytes(last[34..42].try_into().unwrap()), -s.s);
    }
}

#[test]
fn robustness_variants_shift_the_noises() {
    let mut base = Outcome::default();
    Fin01::run(&seed(3), &mut base).unwrap();
    let mut zero = Outcome::default();
    run_perturbed_with(&seed(3), 1, Fx64::ZERO, &mut zero).unwrap();
    assert_eq!(zero.trace_digest(), base.trace_digest());
    let mut big = Outcome::default();
    run_perturbed_with(&seed(3), 1, Fx64::from_ratio(1, 2), &mut big).unwrap();
    assert_ne!(big.trace_digest(), base.trace_digest());
    assert!(Fin01::run_perturbed(&seed(3), 0, &mut zero).is_err());
    assert!(Fin01::run_perturbed(&seed(3), 9, &mut zero).is_err());
}

/// AI plan, stage 1: a run cut at any day and continued from a clone is bit-identical to the uninterrupted run.
#[test]
fn a_cloned_state_continues_bit_for_bit() {
    for i in 0..16 {
        let whole = simulate(&seed(i), None, None).unwrap();
        for cut in [0usize, 1, 2, 511, 512, 513, 700, 767, 768] {
            let mut st = State::new(&seed(i));
            st.advance_to(cut, None).unwrap();
            let copy = st.clone();
            assert_eq!(st.finish(None).unwrap(), whole, "seed {i}, cut {cut}");
            assert_eq!(copy.finish(None).unwrap(), whole, "seed {i}, cut {cut}, clone");
        }
    }
}

/// A resumed state keeps its past and redraws only the future noises; at day 0 it is the attempt of the fresh seed.
#[test]
fn resuming_with_fresh_randomness_changes_only_the_future() {
    let (a, b) = (seed(5), seed(6));
    assert_eq!(State::new(&a).resume(&b).finish(None).unwrap(), simulate(&b, None, None).unwrap());
    let whole = simulate(&a, None, None).unwrap();
    let mut st = State::new(&a);
    st.advance_to(600, None).unwrap();
    let mut differs = 0;
    for k in 100..116 {
        let r = st.resume(&seed(k));
        assert_eq!((r.day(), r.price(), r.fundamentalist_share()), (st.day(), st.price(), st.fundamentalist_share()));
        let end = r.clone().finish(None).unwrap();
        assert_eq!(r.finish(None).unwrap(), end, "a resume is deterministic");
        assert!(end.s >= st.largest_fall().raw());
        differs += u32::from(end != whole);
    }
    assert!(differs > 0, "fresh randomness never changed the future");
    // An odd cut resumes the second normal of a pair: the same property.
    let mut odd = State::new(&a);
    odd.advance_to(601, None).unwrap();
    assert_eq!(odd.resume(&a).finish(None).unwrap(), whole);
}

/// Known case (TDD §12, validation 1): the stylised facts of daily returns. Run with
/// `cargo test --release -p table-fin-01-v2 -- --ignored --nocapture ensemble`.
#[test]
#[ignore = "statistics over 2,048 attempts"]
fn ensemble() {
    let n = 2_048u32;
    let (mut mean_abs, mut s_all, mut d_all): (f64, Vec<f64>, Vec<f64>) = (0.0, Vec::new(), Vec::new());
    for i in 0..n {
        let r = run_summary(&seed(i)).unwrap();
        mean_abs += q(r.mean_abs_return);
        s_all.push(q(r.s));
        d_all.push(q(r.drawdown));
    }
    let nf = f64::from(n);
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let sd = |v: &[f64]| (v.iter().map(|x| (x - mean(v)) * (x - mean(v))).sum::<f64>() / (v.len() as f64 - 1.0)).sqrt();
    println!("mean |r| per window {:.3} (S&P 500 1980–2007: 0.713)", mean_abs / nf);
    println!("S: mean {:.2} %, sd {:.2}; largest one-day fall in 256 days", mean(&s_all), sd(&s_all));
    println!("peak-to-trough D: mean {:.2} %, sd {:.2} (s_D, TDD row 26)", mean(&d_all), sd(&d_all));
    println!("s_D raw (Q32.32): {}", (sd(&d_all) * 4_294_967_296.0).round() as i64);
}
