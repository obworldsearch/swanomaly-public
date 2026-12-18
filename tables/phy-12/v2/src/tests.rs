// Statistics printed in f64 by the tests only; no float reaches the simulator.
#![allow(clippy::float_arithmetic, clippy::cast_precision_loss, clippy::many_single_char_names)]

extern crate std;

use std::println;
use std::vec::Vec;

use super::*;

fn seed(i: u32) -> [u8; 32] {
    swanomaly_primitives::hash::tagged_hash_parts(
        swanomaly_primitives::tags::GOLDEN,
        &[&Phy12::TABLE_ID.to_le_bytes(), &Phy12::VERSION.to_le_bytes(), &i.to_le_bytes()],
    )
}

fn q(v: i64) -> f64 {
    v as f64 / 4_294_967_296.0
}

#[test]
fn the_frozen_tables_are_consistent() {
    assert_eq!(MU_PREFIX[0], 0);
    for i in 0..BINS {
        assert_eq!(MU_PREFIX[i + 1], MU_PREFIX[i] + MU[i], "prefix {i}");
        let mu = q(MU[i] as i64);
        assert_eq!(u64::from(MODE[i]), mu.floor() as u64, "mode {i}");
        // The mode probability against the Poisson formula, in f64 (tests only), and a cumulative value near one half.
        let k = f64::from(MODE[i]);
        let ln_fact: f64 = (2..=MODE[i]).map(|j| f64::from(j).ln()).sum();
        let p = (-mu + k * mu.ln() - ln_fact).exp();
        let pm = P_MODE[i] as f64 / 18_446_744_073_709_551_616.0;
        assert!((pm - p).abs() < 1e-9 * p.max(1e-3), "P_MODE {i}: {pm} against {p}");
        let fm = F_MODE[i] as f64 / 18_446_744_073_709_551_616.0;
        assert!(fm > 0.3 && fm < 0.95 && fm >= pm, "F_MODE {i}: {fm}");
    }
    // The fit reproduces the 14,846 events of record 5201 in the window.
    assert!((q(MU_PREFIX[BINS] as i64) - 14_846.0).abs() < 1e-3);
    // The J/psi bin is the largest mean and the peak is where the PDG mass puts it.
    let top = (0..BINS).max_by_key(|&i| MU[i]).unwrap();
    assert!((106..=112).contains(&top), "top bin {top}");
    assert!(q(MU[top] as i64) > 300.0);
}

#[test]
fn poisson_inversion_has_the_right_law() {
    // 200,000 draws at a small mean, a medium mean and the J/psi bin (several hundred): mean and variance of a Poisson law,
    // within five standard errors.
    let top = (0..BINS).max_by_key(|&i| MU[i]).unwrap();
    for bin in [280usize, 40, top] {
        let mut prng = Prng::substream(&seed(7), 1);
        let n = 200_000u32;
        let (mut s, mut s2) = (0.0f64, 0.0f64);
        for _ in 0..n {
            let c = f64::from(Core::draw(bin, &mut prng));
            s += c;
            s2 += c * c;
        }
        let nf = f64::from(n);
        let mean = s / nf;
        let var = s2 / nf - mean * mean;
        let mu = q(MU[bin] as i64);
        assert!((mean - mu).abs() < 5.0 * (mu / nf).sqrt(), "bin {bin}: mean {mean} against {mu}");
        assert!(
            (var - mu).abs() < 5.0 * mu * (2.0 / nf).sqrt() + 0.02 * mu.sqrt(),
            "bin {bin}: variance {var} against {mu}"
        );
    }
}

/// The walk from the mode is an exact inversion: against the cumulative law summed from scratch (f64), at several means.
#[test]
fn the_sampler_inverts_the_cumulative_law() {
    let top = (0..BINS).max_by_key(|&i| MU[i]).unwrap();
    for bin in [280usize, 40, top] {
        let mu = q(MU[bin] as i64);
        // The CDF at integers around the mean, from scratch.
        let mut cdf = std::vec::Vec::new();
        let mut p = (-mu).exp();
        let mut acc = 0.0f64;
        let mut k = 0u32;
        let mut ln_p = -mu;
        loop {
            acc += (ln_p).exp();
            cdf.push(acc);
            k += 1;
            ln_p += mu.ln() - f64::from(k).ln();
            if acc > 1.0 - 1e-15 || k > 3000 {
                break;
            }
        }
        let _ = &mut p;
        // A grid of probabilities: the count returned for u = F(k) − ε is k, for u = F(k) + ε it is k + 1 (exact at the step).
        for kk in (0..cdf.len().saturating_sub(1)).step_by(7) {
            let lo = cdf[kk];
            if lo < 1e-6 || lo > 1.0 - 1e-6 {
                continue;
            }
            // A step of one thousandth of the local probability mass either side of the cumulative value.
            let step = 1e-3 * (cdf[kk + 1] - cdf[kk]);
            for (delta, want) in [(-step, kk as u16), (step, kk as u16 + 1)] {
                let u = ((lo + delta) * 18_446_744_073_709_551_616.0) as u64;
                let mut src = Words([(u >> 32) as u32, u as u32].into_iter().collect());
                assert_eq!(Core::draw(bin, &mut src), want, "bin {bin}, k {kk}, delta {delta}");
            }
        }
    }
}

struct Words(std::collections::VecDeque<u32>);
impl UniformSource for Words {
    fn next_word(&mut self) -> u32 {
        self.0.pop_front().unwrap()
    }
}

#[test]
fn deviance_matches_the_formula() {
    // n = 12, mu = 8: 2 (12 ln 1.5 − 4) = 1.7302...
    let d = q(deviance(12, Fx64::from_int(8)).raw());
    assert!((d - 2.0 * (12.0 * 1.5f64.ln() - 4.0)).abs() < 1e-6);
    assert_eq!(deviance(8, Fx64::from_int(8)), Fx64::ZERO);
    assert_eq!(deviance(3, Fx64::from_int(8)), Fx64::ZERO);
}

#[test]
fn run_is_deterministic_bounded_and_checkpointed() {
    let (mut a, mut b, mut c) = (Outcome::default(), Outcome::default(), Outcome::default());
    Phy12::run(&seed(0), &mut a).unwrap();
    Phy12::run(&seed(0), &mut b).unwrap();
    Phy12::run(&seed(1), &mut c).unwrap();
    assert_eq!(a.trace_digest(), b.trace_digest());
    assert_ne!(a.trace_digest(), c.trace_digest());
    for i in 0..64 {
        let s = run_summary(&seed(i)).unwrap();
        assert!(q(s.s) >= 0.0 && q(s.s) < 20.0, "S {}", q(s.s));
        assert_eq!(s.s & 0xFFFF, 0, "Q16.16");
        assert!((W_MIN..=W_MAX).contains(&(s.width as usize)));
        assert!(s.start as usize + s.width as usize <= BINS);
        assert!(s.z3 <= 18 * 300);
        let mut o = Outcome::default();
        Phy12::run(&seed(i), &mut o).unwrap();
        assert_eq!(o.extreme_s.raw(), s.s);
        for d in &o.descriptor[..DESCRIPTOR_LEN] {
            assert!(d.raw() >= -65_536 && d.raw() <= 65_536, "descriptor {d:?}");
        }
        assert_eq!(o.checkpoints[0].as_bytes().len(), CHECKPOINT_BYTES);
        // Slot 59 and the repeated slots 60 … 63 hold the final state: 300 bins done, all counts in.
        for slot in 59..64 {
            let last = o.checkpoints[slot].as_bytes();
            assert_eq!(u16::from_le_bytes([last[0], last[1]]), 300);
            assert_eq!(u32::from(u16::from_le_bytes([last[2], last[3]])), s.total);
        }
        // The running Z of the last checkpoint is S before the Q16.16 rounding.
        let z = i64::from_le_bytes(o.checkpoints[63].as_bytes()[4..12].try_into().unwrap());
        assert_eq!(z & !0xFFFF, s.s);
    }
}

#[test]
fn the_counts_are_a_plausible_spectrum() {
    // 14,846 events expected in total, a few standard errors of the mean at most.
    let totals: Vec<u32> = (0..32).map(|i| run_summary(&seed(i)).unwrap().total).collect();
    let mean = f64::from(totals.iter().sum::<u32>()) / 32.0;
    assert!((mean - 14_846.0).abs() < 120.0, "mean total {mean}");
}

#[test]
fn robustness_variants_shift_the_words() {
    let mut base = Outcome::default();
    Phy12::run(&seed(3), &mut base).unwrap();
    let mut zero = Outcome::default();
    run_perturbed_with(&seed(3), 1, Fx64::ZERO, &mut zero).unwrap();
    assert_eq!(zero.trace_digest(), base.trace_digest());
    let mut big = Outcome::default();
    run_perturbed_with(&seed(3), 1, Fx64::from_ratio(1, 2), &mut big).unwrap();
    assert_ne!(big.trace_digest(), base.trace_digest());
    assert!(Phy12::run_perturbed(&seed(3), 0, &mut zero).is_err());
    assert!(Phy12::run_perturbed(&seed(3), 9, &mut zero).is_err());
}

/// The scan: the best window of the whole attempt equals a direct search over every window.
#[test]
fn the_incremental_scan_equals_a_direct_search() {
    for i in 0..8 {
        let r = simulate(&seed(i), None, None).unwrap();
        let mut st = State::new(&seed(i));
        st.advance_to(BINS, None).unwrap();
        let counts = st.core.counts;
        let mut best: Option<(Fx64, usize, usize)> = None;
        let mut z3 = 0;
        for w in W_MIN..=W_MAX {
            for start in 0..=BINS - w {
                let n: u32 = counts[start..start + w].iter().map(|c| u32::from(*c)).sum();
                let mu = Fx64::from_raw((MU_PREFIX[start + w] - MU_PREFIX[start]) as i64);
                let d = deviance(n, mu);
                if d > Fx64::from_int(9) {
                    z3 += 1;
                }
                let better = match best {
                    None => true,
                    Some((bd, bs, bw)) => d > bd || (d == bd && (w, start) < (bw, bs)),
                };
                if better {
                    best = Some((d, start, w));
                }
            }
        }
        let (d, start, w) = best.unwrap();
        assert_eq!(sqrt(d).raw() & !0xFFFF, r.s, "seed {i}");
        assert_eq!((start as u32, w as u32), (r.start, r.width), "seed {i}");
        assert_eq!(z3, r.z3, "seed {i}");
    }
}

/// AI plan, stage 1: a run cut at any bin and continued from a clone is bit-identical to the uninterrupted run.
#[test]
fn a_cloned_state_continues_bit_for_bit() {
    for i in 0..16 {
        let whole = simulate(&seed(i), None, None).unwrap();
        for cut in [0usize, 1, 2, 3, 149, 150, 299, 300] {
            let mut st = State::new(&seed(i));
            st.advance_to(cut, None).unwrap();
            let copy = st.clone();
            assert_eq!(st.finish(None).unwrap(), whole, "seed {i}, cut {cut}");
            assert_eq!(copy.finish(None).unwrap(), whole, "seed {i}, cut {cut}, clone");
        }
    }
}

/// A resumed state keeps its past and redraws only the future bins; at bin 0 it is the attempt of the fresh seed.
#[test]
fn resuming_with_fresh_randomness_changes_only_the_future() {
    let (a, b) = (seed(5), seed(6));
    assert_eq!(State::new(&a).resume(&b).finish(None).unwrap(), simulate(&b, None, None).unwrap());
    let whole = simulate(&a, None, None).unwrap();
    let mut st = State::new(&a);
    st.advance_to(200, None).unwrap();
    let mut differs = 0;
    for k in 100..116 {
        let r = st.resume(&seed(k));
        assert_eq!((r.bins(), r.total(), r.largest_z()), (st.bins(), st.total(), st.largest_z()));
        let end = r.clone().finish(None).unwrap();
        assert_eq!(r.finish(None).unwrap(), end, "a resume is deterministic");
        assert!(end.s >= (st.largest_z().raw() & !0xFFFF));
        differs += u32::from(end != whole);
    }
    assert!(differs > 0, "fresh randomness never changed the future");
    assert_eq!(st.resume(&a).finish(None).unwrap(), whole);
}

/// Known case (TDD §10): the look-elsewhere effect. Over a few thousand attempts of a fully known spectrum, the largest local
/// significance is far above the 1-window value. Run with `cargo test --release -p table-phy-12-v1 -- --ignored --nocapture ensemble`.
#[test]
#[ignore = "statistics over 4,096 attempts"]
fn ensemble() {
    let n = 4_096u32;
    let mut s_all: Vec<f64> = Vec::new();
    let mut widths = [0u32; W_MAX + 1];
    for i in 0..n {
        let r = run_summary(&seed(i)).unwrap();
        s_all.push(q(r.s));
        widths[r.width as usize] += 1;
    }
    s_all.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mean = s_all.iter().sum::<f64>() / f64::from(n);
    println!(
        "S: mean {mean:.3} sigma, median {:.3}, 99th percentile {:.3}, max {:.3}",
        s_all[s_all.len() / 2],
        s_all[s_all.len() * 99 / 100],
        s_all[s_all.len() - 1]
    );
    println!("width of the maximal window (3 … 20 bins): {:?}", &widths[W_MIN..]);
}

/// Research (README): how far a robustness variant moves the counts and S. Run with `-- --ignored --nocapture shift`.
#[test]
#[ignore = "research"]
fn shift() {
    let mut changed = 0usize;
    let mut moved = Vec::new();
    for i in 0..200u32 {
        let base = simulate(&seed(i), None, None).unwrap();
        let mut a = State::new(&seed(i));
        a.advance_to(BINS, None).unwrap();
        for j in 1..=8u16 {
            let p = Perturbation::new(&seed(i), j, EPS_ROBUST, PerturbationKind::Shift).unwrap();
            let mut b0 = Prng::substream(&seed(i), 1);
            let mut src = p.wrap(&mut b0);
            let mut core = Core::new();
            core.run_to(BINS, &mut src, None).unwrap();
            changed += (0..BINS).filter(|&k| core.counts[k] != a.core.counts[k]).count();
            let r = core.conclude(None).unwrap();
            moved.push(q(r.s) - q(base.s));
        }
    }
    moved.sort_by(|x, y| x.partial_cmp(y).unwrap());
    println!("bins changed per variant: {:.2}", changed as f64 / 1600.0);
    println!(
        "S shift: min {:.3}, 10% {:.3}, median {:.3}, 90% {:.3}, max {:.3}",
        moved[0], moved[160], moved[800], moved[1440], moved[1599]
    );
}
