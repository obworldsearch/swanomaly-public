use super::*;
use crate::trace::{CheckpointWriter, trace_digest};
use proptest::prelude::*;
use swanomaly_fixmath::trans;
use swanomaly_prng::Prng;

/// Bundle strength max_k F_k / N in threshold units, from sorted thresholds.
fn els_strength(sorted: &[Fx64]) -> Fx64 {
    let n = u32::try_from(sorted.len()).unwrap();
    let mut b = ElsBundle::new(n).unwrap();
    for x in sorted {
        b.push(x.raw());
    }
    Fx64::from_raw(i64::try_from(b.max_load() / i128::from(n)).unwrap())
}

fn mean_strength(n: usize, runs: u8, law: impl Fn(Fx64) -> Fx64) -> Fx64 {
    let mut acc = Fx64::ZERO;
    for r in 0..runs {
        let u = sorted_uniforms(n, &mut Prng::substream(&[r; 32], 1));
        let x: Vec<Fx64> = u.iter().map(|v| law(*v)).collect();
        acc = acc.add(els_strength(&x));
    }
    acc.div_int(i64::from(runs))
}

#[test]
fn els_uniform_critical_load_is_one_quarter() {
    // Pradhan, Hansen & Chakrabarti (2010), Sec. III.A.2: σ_c = 1/4 for uniform thresholds on
    // [0, 1] (MAT-03 row 4). Finite-size corrections shrink as N grows.
    let quarter = Fx64::from_ratio(1, 4);
    let small = mean_strength(1 << 10, 16, |u| u).sub(quarter).abs();
    let large = mean_strength(1 << 16, 4, |u| u).sub(quarter).abs();
    assert!(large < Fx64::from_ratio(1, 200), "N = 2^16: |σ − 1/4| = {large:?}");
    assert!(small < Fx64::from_ratio(1, 50), "N = 2^10: |σ − 1/4| = {small:?}");
}

/// Weibull thresholds x = (−ln(1 − u))^(1/ρ) (monotone, so sorted uniforms give sorted values).
fn weibull(u: Fx64, rho: i64) -> Fx64 {
    let one_minus = Fx64::ONE.sub(u).max(Fx64::EPSILON);
    let e = trans::ln(one_minus).neg();
    if e <= Fx64::ZERO {
        return Fx64::ZERO;
    }
    trans::exp(trans::ln(e).div_int(rho))
}

#[test]
fn els_weibull_strength_matches_the_closed_form() {
    // Global load sharing with Weibull strengths: (ρe)^(−1/ρ); 0.429 at ρ = 2 (Hidalgo et al.
    // 2002, p. 3, IND-04 row 20) and 0.5933994 at ρ = 5 (Pradhan et al. 2010, Sec. III.A.4,
    // MAT-03 row 4).
    let rho2 = mean_strength(1 << 14, 4, |u| weibull(u, 2));
    assert!(rho2.sub(Fx64::from_ratio(429, 1_000)).abs() < Fx64::from_ratio(1, 100), "{rho2:?}");
    let rho5 = mean_strength(1 << 14, 4, |u| weibull(u, 5));
    assert!(rho5.sub(Fx64::from_ratio(5_933_994, 10_000_000)).abs() < Fx64::from_ratio(1, 100), "{rho5:?}");
}

/// Naive ELS bursts from the definition: records of F_k, burst = gap to the next record.
fn naive_bursts(x: &[i64]) -> (Vec<Burst>, Burst) {
    let n = x.len();
    let loads: Vec<i128> = (0..n).map(|k| i128::from(u32::try_from(n - k).unwrap()) * i128::from(x[k])).collect();
    let mut records = Vec::new();
    let mut best = i128::MIN;
    for (k, l) in loads.iter().enumerate() {
        if records.is_empty() || *l > best {
            records.push(k);
            best = *l;
        }
    }
    let to_burst = |a: usize, b: usize| Burst {
        start: u32::try_from(a + 1).unwrap(),
        size: u32::try_from(b - a).unwrap(),
        record_load: loads[a],
    };
    let bursts = records.windows(2).map(|w| to_burst(w[0], w[1])).collect();
    (bursts, to_burst(*records.last().unwrap(), n))
}

#[test]
fn lls_equal_thresholds_fail_in_one_burst_at_half_the_threshold() {
    let t = 1u32 << 31; // 0.5
    let mut ring = LlsRing::new(&[t; 64]).unwrap();
    let first = ring.step().unwrap();
    assert_eq!((first.element, first.load_increase), (0, true));
    assert_eq!(first.x, Fx64::from_ratio(1, 4));
    let mut count = 1;
    while let Some(f) = ring.step() {
        assert!(!f.load_increase);
        count += 1;
    }
    assert_eq!((count, ring.bursts(), ring.broken()), (64, 1, 64));
    assert_eq!(ring.longest_run(), (64, 0));
    assert!(LlsRing::new(&[]).is_err());
}

#[test]
fn lls_strength_falls_with_size() {
    // Kloster et al. (1997), Eqs. 64 and 68: the LLS bundle strength x_max falls like 1 / ln N
    // (MAT-09 §2.2), so larger rings are weaker on average; x_max ∈ (t_min / 2, 1/2) (MAT-09 §5).
    let mean_x = |n: usize| {
        let mut acc = Fx64::ZERO;
        for r in 0..8u8 {
            let mut src = Prng::substream(&[r; 32], 1);
            let t: Vec<u32> = (0..n).map(|_| src.next_u32()).collect();
            let mut ring = LlsRing::new(&t).unwrap();
            while ring.step().is_some() {}
            let t_min = Fx64::from_raw(i64::from(*t.iter().min().unwrap()));
            assert!(ring.x() >= t_min.div_int(2) && ring.x() < Fx64::HALF);
            acc = acc.add(ring.x());
        }
        acc.div_int(8)
    };
    let (small, large) = (mean_x(256), mean_x(16_384));
    assert!(large < small, "x_max(16384) = {large:?} ≥ x_max(256) = {small:?}");
}

/// Naive LLS: recompute every intact element's broken neighbours and pick the minimum key.
fn naive_lls(t: &[u32]) -> Vec<(u32, bool)> {
    let n = t.len();
    let mut broken = vec![false; n];
    let (mut xn, mut xd) = (0u128, 1u128);
    let mut out = Vec::new();
    for _ in 0..n {
        let m_of = |i: usize, broken: &[bool]| -> u128 {
            let (mut l, mut r) = (0u128, 0u128);
            let mut j = (i + n - 1) % n;
            while broken[j] && j != i {
                l += 1;
                j = (j + n - 1) % n;
            }
            let mut j = (i + 1) % n;
            while broken[j] && j != i {
                r += 1;
                j = (j + 1) % n;
            }
            l + r
        };
        let mut best: Option<(usize, u128)> = None;
        for i in (0..n).filter(|&i| !broken[i]) {
            let m = m_of(i, &broken);
            let better = best.is_none_or(|(b, mb)| u128::from(t[i]) * (2 + mb) < u128::from(t[b]) * (2 + m));
            if better {
                best = Some((i, m));
            }
        }
        let (i, m) = best.unwrap();
        let inc = u128::from(t[i]) * xd > xn * (2 + m);
        if inc {
            (xn, xd) = (u128::from(t[i]), 2 + m);
        }
        broken[i] = true;
        out.push((u32::try_from(i).unwrap(), inc));
    }
    out
}

#[test]
fn grid_single_failure_shares_with_the_four_neighbours() {
    let mut load = vec![10i64; 25];
    load[12] = 200;
    let mut grid = GridLls::new(5, 5, load, vec![100; 25]).unwrap();
    let g = grid.generation();
    assert_eq!(g, GridGeneration { failed_now: 1, failed_total: 1, absorbed: 0 });
    for c in [7, 11, 13, 17] {
        assert_eq!(grid.load(c), 60);
    }
    assert!(grid.is_failed(12));
    assert_eq!(grid.generation().failed_now, 0);
}

#[test]
fn grid_corner_failure_feeds_the_abutment_and_remainders_go_in_row_major_order() {
    let mut load = vec![0i64; 9];
    load[0] = 7;
    let mut grid = GridLls::new(3, 3, load, vec![5; 9]).unwrap();
    grid.generation();
    // Receivers in row-major order: (0, −1) abutment, (−1, 0) abutment, (1, 0), (0, 1);
    // 7 = 4 × 1 + 3: the first three get 2.
    assert_eq!(grid.absorbed(), 4);
    assert_eq!((grid.load(1), grid.load(3)), (2, 1));
}

#[test]
fn grid_cascade_skips_failed_cells_and_conserves_load() {
    let mut src = Prng::substream(&[8; 32], 1);
    let load: Vec<i64> = (0..1_024).map(|_| 900 + i64::from(src.next_u32() % 200)).collect();
    let strength: Vec<i64> = (0..1_024).map(|_| 950 + i64::from(src.next_u32() % 400)).collect();
    let total: i64 = load.iter().sum();
    let mut grid = GridLls::new(32, 32, load, strength).unwrap();
    let mut generations = 0;
    loop {
        let g = grid.generation();
        let interior: i64 = (0..1_024).map(|c| grid.load(c)).sum();
        assert_eq!(interior + g.absorbed, total);
        if g.failed_now == 0 {
            break;
        }
        generations += 1;
        assert!(generations <= 1_024);
    }
    assert!(GridLls::new(2, 2, vec![0; 3], vec![0; 4]).is_err());
}

/// MAT-09-shaped run: 64 checkpoints of (step, x, bursts, longest run).
fn lls_digest(seed: &[u8; 32]) -> [u8; 32] {
    let mut src = Prng::substream(seed, 1);
    let t: Vec<u32> = (0..4_096).map(|_| src.next_u32()).collect();
    let mut ring = LlsRing::new(&t).unwrap();
    let mut cps = Vec::new();
    while let Some(f) = ring.step() {
        if (f.step + 1) % 64 == 0 {
            let (len, start) = ring.longest_run();
            let mut w = CheckpointWriter::new();
            w.u32(f.step).fx64(f.x).u32(ring.bursts()).u32(len).u32(start);
            cps.push(w.finish().unwrap());
        }
    }
    assert_eq!(cps.len(), 64);
    trace_digest(&cps)
}

/// MAT-03-shaped run: 64 checkpoints of (k, record load, record index, bursts).
fn els_digest(seed: &[u8; 32]) -> [u8; 32] {
    let x = sorted_uniforms(4_096, &mut Prng::substream(seed, 1));
    let mut b = ElsBundle::new(4_096).unwrap();
    let mut cps = Vec::new();
    for (k, v) in x.iter().enumerate() {
        b.push(v.raw());
        if (k + 1) % 64 == 0 {
            let mut w = CheckpointWriter::new();
            w.u32(b.broken()).i128(b.max_load()).u32(b.record_index()).u32(b.bursts());
            cps.push(w.finish().unwrap());
        }
    }
    trace_digest(&cps)
}

#[test]
fn same_seed_same_trace() {
    // Pinned regression vectors: any change of draw order, arithmetic or tie rule shows here.
    let pinned = [
        "98d4439389079dda78348f70ca5698d24ac1439d839f31d07affd8d71223cdf7",
        "7cc7d023731eee01010b868a56babc9401c76b1fe7b403efb57560a1a2ad9109",
    ];
    for (f, pin) in [lls_digest, els_digest].into_iter().zip(pinned) {
        let a = f(&[3; 32]);
        assert_eq!(a, f(&[3; 32]));
        assert_eq!(hex::encode(a), pin);
        assert_ne!(a, f(&[4; 32]));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn els_stream_matches_the_definition(mut x in proptest::collection::vec(0i64..1_000_000, 1..200)) {
        x.sort_unstable();
        let mut b = ElsBundle::new(u32::try_from(x.len()).unwrap()).unwrap();
        let bursts: Vec<Burst> = x.iter().filter_map(|v| b.push(*v)).collect();
        let (expected, last) = naive_bursts(&x);
        prop_assert_eq!(&bursts, &expected);
        prop_assert_eq!(b.final_burst(), last);
        let total: u32 = bursts.iter().map(|b| b.size).sum::<u32>() + last.size;
        prop_assert_eq!(total, u32::try_from(x.len()).unwrap());
    }

    #[test]
    fn lls_heap_matches_the_naive_rule(t in proptest::collection::vec(any::<u32>(), 1..40)) {
        let mut ring = LlsRing::new(&t).unwrap();
        let mut got = Vec::new();
        while let Some(f) = ring.step() {
            got.push((f.element, f.load_increase));
        }
        prop_assert_eq!(got, naive_lls(&t));
    }

    #[test]
    fn sorted_uniforms_are_sorted_in_unit_interval(seed in any::<[u8; 32]>(), n in 1usize..300) {
        let u = sorted_uniforms(n, &mut Prng::substream(&seed, 1));
        prop_assert_eq!(u.len(), n);
        prop_assert!(u.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(u.iter().all(|v| *v >= Fx64::ZERO && *v <= Fx64::ONE));
    }
}
