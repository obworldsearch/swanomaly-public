//! Tests of the ATM-03 v2 reference simulator (the v1 simulator, ADR 0163).

extern crate std;

use super::*;

fn seed(i: u32) -> [u8; 32] {
    // Golden seed of §9.8 without depending on swanomaly-consensus.
    swanomaly_primitives::hash::tagged_hash_parts(
        swanomaly_primitives::tags::GOLDEN,
        &[&1003u32.to_le_bytes(), &1u32.to_le_bytes(), &i.to_le_bytes()],
    )
}

/// |a − b| ≤ tol, Q32.32 raw.
fn close(a: Fx64, b: Fx64, tol: i64) -> bool {
    (a.raw() - b.raw()).abs() <= tol
}

#[test]
fn frozen_constants_match_the_tdd() {
    // Exact-rational values rounded to nearest (README); checked here against Q32.32 arithmetic.
    let ratio = |n: i64, d: i64| Fx64::from_ratio(n, d);
    assert!(close(INV_PHI_S, ratio(10_000, 197), 1));
    assert!(close(INV_PHI_C, ratio(1_000, 237), 1));
    assert!(close(INV_BETA_1, ratio(10_000, 234), 1));
    assert!(close(INV_BETA_2, ratio(1_000, 403), 1));
    assert!(close(INV_ETA_1, ratio(100, 421), 1));
    assert!(close(INV_ETA_2, ratio(1, 39), 1));
    assert!(close(THETA, ratio(208, 10), 1));
    assert!(close(SD_W.mul(SD_W), ratio(37, 10), 4));
    assert!(close(AR[0], ratio(77, 100), 1) && close(AR[1], ratio(-13, 100), 1));
    assert!(close(AR[2], ratio(74, 1_000), 1) && close(AR[3], ratio(39, 1_000), 1));
    assert!(close(SEAS_SIN, ratio(21, 10), 1) && close(SEAS_COS, ratio(47, 10), 1));
    assert!(close(TMAX_0, ratio(193, 10), 1) && close(TMAX_PC1, ratio(-148, 100), 1));
    assert!(close(TMAX_RAIN, ratio(-283, 100_000), 1));
    assert!(close(ANGLE_PER_DAY.mul_int(365), Fx64::TWO_PI, 365));
    assert!(close(EPS_ROBUST, ratio(5, 100), 1));
    // ζ_c = ν φ_c² / (2π) and 1/Λ_i = 2π / (λ_i φ_s² A_ext), A_ext = 564².
    let zeta = ratio(216, 10).mul(ratio(237, 1_000)).mul(ratio(237, 1_000)).div(Fx64::TWO_PI);
    // Four floored Q32.32 products: about 10⁻⁶ relative.
    assert!(close(ZETA_C, zeta, 2_048), "{} {}", ZETA_C.raw(), zeta.raw());
    // Exact integers: gap × λ_i φ_s² A_ext = 2π within 10⁻⁹ relative (φ_s² = 38,809 × 10⁻⁸).
    let area = 564i128 * 564;
    for (gap, lam_num, lam_den) in [(MEAN_GAP_1, 155i128, 1_000_000i128), (MEAN_GAP_2, 554, 100_000)] {
        let lhs = i128::from(gap.raw()) * lam_num * 38_809 * area;
        let rhs = i128::from(Fx64::TWO_PI.raw()) * lam_den * 100_000_000;
        assert!((lhs - rhs).abs() < rhs / 1_000_000_000, "{lhs} {rhs}");
    }
    // Storm caps ⌈μ + 10 √μ⌉ with μ = 1,008 h / mean gap.
    for (ty, gap) in MEAN_GAP.iter().enumerate() {
        let mu = Fx64::from_int(1_008).div(*gap);
        let bound = mu.add(sqrt(mu).mul_int(10));
        assert_eq!(STORM_CAP[ty], usize::try_from(bound.floor_int() + 1).unwrap());
    }
    assert_eq!((CHECKPOINTS, CHECKPOINT_BYTES), (64, 148));
    // T̄ of July: 19.3 − 1.48 × mean(2.1 sin + 4.7 cos) over days 182 … 212.
    let t = t_bar();
    assert!(t > Fx64::from_int(25) && t < Fx64::from_int(28), "{t:?}");
}

#[test]
fn run_is_deterministic_and_traced_runs_agree() {
    struct Count(u32);
    impl TraceSink for Count {
        fn step(&mut self, _step: u32, state: &[Fx64]) {
            assert_eq!(state.len(), 3);
            self.0 += 1;
        }
    }
    let (mut a, mut b, mut c) = (Outcome::default(), Outcome::default(), Outcome::default());
    Atm03::run(&seed(0), &mut a).unwrap();
    Atm03::run(&seed(0), &mut b).unwrap();
    let mut sink = Count(0);
    Atm03::run_traced(&seed(0), &mut c, &mut sink).unwrap();
    assert_eq!(sink.0, u32::try_from(HOURS).unwrap());
    assert_eq!(a.trace_digest(), b.trace_digest());
    assert_eq!(a.trace_digest(), c.trace_digest());
    assert_eq!((a.extreme_s, a.descriptor), (c.extreme_s, c.descriptor));
    assert!(a.checkpoints.iter().all(|cp| cp.as_bytes().len() == CHECKPOINT_BYTES));
    let mut other = Outcome::default();
    Atm03::run(&seed(1), &mut other).unwrap();
    assert_ne!(a.trace_digest(), other.trace_digest());
    assert_eq!(run_stats(&seed(0)).unwrap().s, a.extreme_s.raw());
    // The last checkpoint carries S.
    let last = a.checkpoints[CHECKPOINTS - 1].as_bytes();
    assert_eq!(u32::from_le_bytes(last[..4].try_into().unwrap()), 767);
    assert_eq!(i64::from_le_bytes(last[4..12].try_into().unwrap()), a.extreme_s.raw());
}

#[test]
fn robustness_variants_perturb_intensities_only() {
    let (mut base, mut v1, mut again) = (Outcome::default(), Outcome::default(), Outcome::default());
    Atm03::run(&seed(2), &mut base).unwrap();
    Atm03::run_perturbed(&seed(2), 1, &mut v1).unwrap();
    Atm03::run_perturbed(&seed(2), 1, &mut again).unwrap();
    assert_ne!(base.trace_digest(), v1.trace_digest());
    assert_eq!(v1.trace_digest(), again.trace_digest());
    assert_eq!(Atm03::run_perturbed(&seed(2), 0, &mut v1), Err(SimError::Unsupported));
    assert_eq!(Atm03::run_perturbed(&seed(2), 9, &mut v1), Err(SimError::Unsupported));
    // Same storms: the storm counters of every checkpoint agree.
    Atm03::run_perturbed(&seed(2), 4, &mut v1).unwrap();
    for (a, b) in base.checkpoints.iter().zip(&v1.checkpoints) {
        assert_eq!(a.as_bytes()[16..20], b.as_bytes()[16..20]);
    }
    // A 5 % intensity noise keeps S within a few tens of per cent.
    let (s0, s1) = (base.extreme_s.raw(), v1.extreme_s.raw());
    assert!((s0 - s1).abs() * 4 < s0, "{s0} {s1}");
}

#[test]
fn descriptor_dimensions_are_in_range() {
    let mut o = Outcome::default();
    for i in 0..6 {
        Atm03::run(&seed(i), &mut o).unwrap();
        for (j, d) in o.descriptor.iter().enumerate() {
            let r = d.raw();
            if j < Atm03::DESCRIPTOR_LEN {
                assert!((-65_536..=65_536).contains(&r), "dimension {} out of [-1, 1]: {r}", j + 1);
            } else {
                assert_eq!(r, 0, "unused dimension {}", j + 1);
            }
        }
        // Duration (d3) counts at least the hour of the peak when S > 0.
        if o.extreme_s > Fx64::ZERO {
            assert!(o.descriptor[2].raw() > 0);
        }
    }
}

#[test]
fn one_cell_deposits_intensity_times_overlap() {
    let mut bins = Bins::new();
    let storm = Storm { t: Fx64::ZERO, x: Fx64::from_int(32), y: Fx64::from_int(32), r: Fx64::from_int(500) };
    // Cell at grid point (15, 15) = (31 km, 31 km), radius 1.5 km, active 2.5 h → 3.0 h, 10 mm/h.
    let (cx, cy) = (Fx64::from_int(31), Fx64::from_int(31));
    let rc = Fx64::from_ratio(3, 2);
    let cell =
        Cell { x: cx, y: cy, r: rc, ts: Fx64::from_ratio(5, 2), te: Fx64::from_int(3), intensity: Fx64::from_int(10) };
    rasterise(&mut bins, &storm, &cell);
    let p = 15 * NG + 15;
    assert_eq!(bins.get(2, p), 5 << 16); // 10 mm/h × 0.5 h
    assert_eq!(bins.get(3, p), 0);
    // Neighbours 2 km away are outside the 1.5 km disc.
    assert_eq!(bins.get(2, p + 1), 0);
    assert_eq!(bins.0.iter().flat_map(|r| r.iter()).filter(|v| **v != 0).count(), 1);
    // A storm disc that misses the point removes the rain.
    let mut bins = Bins::new();
    let far = Storm { r: Fx64::ONE, ..storm };
    rasterise(&mut bins, &far, &Cell { ts: Fx64::ZERO, te: Fx64::ONE, ..cell });
    assert!(bins.0.iter().flat_map(|r| r.iter()).all(|v| *v == 0));
}

/// Model-consistency check of the calibration (TDD §9, §12): mean point rainfall against the
/// analytic Neyman–Scott mean Σ λ_i ν θ / η_i = 0.0804 mm h⁻¹ (rows 10–19, DERIVED), storm counts
/// against Λ_i × 1,008 h, and no truncation.
#[test]
fn mean_rainfall_and_storm_counts_match_the_model() {
    let attempts = 48u32;
    let (mut rain, mut storms, mut capped) = (0i128, [0u64; 2], 0u32);
    for i in 0..attempts {
        let r = run_stats(&seed(100 + i)).unwrap();
        rain += i128::from(r.rain_total);
        storms[0] += u64::from(r.storms[0]);
        storms[1] += u64::from(r.storms[1]);
        capped += r.capped;
    }
    // Mean mm per point and hour, ×10⁶.
    let per_hour = rain * 1_000_000 / (i128::from(attempts) * (POINTS * HOURS) as i128 * 65_536);
    std::eprintln!("mean rain {per_hour} µm/h; storms {storms:?} over {attempts} attempts");
    assert!((72_000..=88_000).contains(&per_hour), "mean rain {per_hour} µm/h, expected about 80,361");
    let type2 = storms[1] * 1_000 / u64::from(attempts);
    assert!((100_000..=120_000).contains(&type2), "type-2 storms ×1000: {type2}, expected 109,719");
    assert_eq!(capped, 0);
}

/// The first 16 golden vectors of `golden/v2.json` are reproduced bit for bit (the whole file is
/// checked by `just conformance`).
#[test]
fn golden_vectors_reproduce() {
    let hex = |b: &[u8]| {
        b.iter().fold(std::string::String::new(), |mut s, x| {
            use core::fmt::Write;
            let _ = write!(s, "{x:02x}");
            s
        })
    };
    let mut rest = GOLDEN_V2;
    let mut checked = 0;
    while let Some(pos) = rest.find("\"seed\":\"") {
        let seed_hex = &rest[pos + 8..pos + 72];
        let d = rest.find("\"trace_digest\":\"").unwrap();
        let digest_hex = &rest[d + 16..d + 80];
        let mut seed = [0u8; 32];
        for (k, byte) in seed.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&seed_hex[2 * k..2 * k + 2], 16).unwrap();
        }
        let mut o = Outcome::default();
        Atm03::run(&seed, &mut o).unwrap();
        assert_eq!(hex(&o.trace_digest()), digest_hex, "golden vector {checked}");
        rest = &rest[d + 80..];
        checked += 1;
        if checked == 16 {
            break;
        }
    }
    assert_eq!(checked, 16);
}

/// AI plan, stage 1: the state is complete. A sweep cut at any hour and continued from a clone is
/// bit-identical to the uninterrupted attempt.
#[test]
fn a_cloned_state_continues_bit_for_bit() {
    for i in 0..3 {
        let mut whole = Outcome::<CHECKPOINTS>::default();
        let stats = run_stats(&seed(i)).unwrap();
        Atm03::run(&seed(i), &mut whole).unwrap();
        for cut in [0usize, 1, 100, 383, 767, 768] {
            let mut o = Outcome::<CHECKPOINTS>::default();
            let mut st = State::new(&seed(i), None, EPS_ROBUST).unwrap();
            st.advance_to(cut, &mut o).unwrap();
            assert_eq!(st.hour(), cut);
            let copy = st.clone();
            let mut o2 = Outcome::<CHECKPOINTS>::default();
            assert_eq!(st.finish(&mut o).unwrap(), stats, "seed {i}, cut {cut}");
            assert_eq!(copy.finish(&mut o2).unwrap(), stats, "seed {i}, cut {cut}, clone");
            assert_eq!(o.trace_digest(), whole.trace_digest(), "seed {i}, cut {cut}: outcome");
        }
    }
}

/// A resumed state keeps its past (what was swept, the storms already started) and redraws only the future.
#[test]
fn resuming_with_fresh_randomness_changes_the_future_only() {
    let mut o = Outcome::<CHECKPOINTS>::default();
    let mut st = State::new(&seed(4), None, EPS_ROBUST).unwrap();
    st.advance_to(400, &mut o).unwrap();
    let whole = run_stats(&seed(4)).unwrap();
    let mut differs = 0;
    for k in 100..108 {
        let r = st.resume(&seed(k)).unwrap();
        assert_eq!((r.hour(), r.running_s()), (400, st.running_s()));
        let end = r.clone().finish(&mut Outcome::default()).unwrap();
        assert_eq!(r.finish(&mut Outcome::default()).unwrap(), end, "a resume is deterministic");
        assert!(end.s >= st.running_s().raw(), "S never falls below the part already swept");
        differs += u32::from(end != whole);
    }
    assert!(differs > 0, "fresh randomness never changed the future");
    // At the end of the window there is nothing left to redraw.
    let mut done = State::new(&seed(4), None, EPS_ROBUST).unwrap();
    done.advance_to(HOURS, &mut Outcome::default()).unwrap();
    assert_eq!(done.resume(&seed(9)).unwrap().finish(&mut Outcome::default()).unwrap(), whole);
    // A robustness variant cannot be resumed.
    assert!(State::new(&seed(4), Some(1), EPS_ROBUST).unwrap().resume(&seed(9)).is_err());
}

/// The Markov chain of S gives the attempt's S, at the end and at every hour swept, and a resume keeps the
/// storms already started.
#[test]
fn the_chain_is_the_attempt_for_s() {
    for i in 0..3 {
        let mut chain = Chain::new(&seed(i));
        let mut state = State::new(&seed(i), None, EPS_ROBUST).unwrap();
        for h in 0..HOURS {
            chain.step().unwrap();
            state.advance_quiet(h + 1).unwrap();
            if h % 97 == 0 || h + 1 == HOURS {
                assert_eq!(chain.running_s(), state.running_s(), "seed {i}, hour {h}");
            }
        }
        assert!(chain.is_finished());
        assert_eq!(chain.running_s().raw(), run_stats(&seed(i)).unwrap().s);
    }
}

#[test]
fn a_resumed_chain_keeps_the_past_and_redraws_the_future() {
    let mut chain = Chain::new(&seed(5));
    for _ in 0..300 {
        chain.step().unwrap();
    }
    let whole = {
        let mut c = chain.clone();
        while !c.is_finished() {
            c.step().unwrap();
        }
        c.running_s()
    };
    let mut differs = 0;
    for k in 50..58 {
        let mut r = chain.resume(&seed(k));
        assert_eq!((r.hour(), r.running_s()), (300, chain.running_s()));
        assert_eq!(r.future_seed(), &seed(k));
        while !r.is_finished() {
            r.step().unwrap();
        }
        assert!(r.running_s() >= chain.running_s());
        differs += u32::from(r.running_s() != whole);
    }
    assert!(differs > 0, "fresh randomness never changed the future");
}
