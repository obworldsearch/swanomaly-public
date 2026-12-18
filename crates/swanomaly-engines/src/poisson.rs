//! Marked-Poisson event engine (GEO-08 §3, §13; reused by AGR-06, MAT-05, SOC-05, SOC-06, LOG-02,
//! LOG-05, URB-03, URB-05, INS-01, INS-02, INS-04 and the FIN-09 catastrophe layer).
//!
//! **Arrivals by inversion of the cumulative intensity** (GEO-08 §3): a fixed number of slots
//! `cap`; slot k draws one unit-rate exponential E_k = −ln u_k, accumulates s_k = Σ E_j and maps it
//! to the event time t_k = Λ⁻¹(s_k). Slots with s_k ≥ Λ(T) are *masked* (no event), never skipped:
//! every slot always consumes exactly one word, so the draw count is fixed (§9.4). An attempt
//! whose last slot is still unmasked is *capped* and flagged, never silently truncated (AGR-06 §3).
//!
//! Intensities provided (all parameters are inputs, hard rule 3): [`ConstantRate`],
//! [`PiecewiseConstant`] (periodic or profiled rates, SOC-05) and [`ConstantThenDecay`] (constant
//! rate, then exponential decay after a switch time: GEO-08 Eq. 1 of Mignan et al. 2017).
//!
//! **Counts**: [`poisson_capped`] draws a Poisson count by counting unit-rate arrivals up to the
//! mean, with exactly `cap + 1` words (MAT-05, FIN-09, INS-01).
//!
//! **Marks** are drawn by the table from its own substreams; [`TruncatedPareto`],
//! [`exponential_mark`] and [`lognormal_mark`] are the inversion samplers the TDDs use.
//!
//! Fixed point: times, intensities and marks in Q32.32; ranges are the table's range analysis
//! (fixmath debug-asserts overflow and saturates in release builds).

use alloc::vec::Vec;

use swanomaly_fixmath::{Fx64, trans};

use crate::EngineError;
use crate::uniform::{UniformSource, unit_exponential};

/// A cumulative intensity Λ(t) on [0, T], non-decreasing, Λ(0) = 0.
pub trait Intensity {
    /// Λ(T): expected number of events over the horizon.
    fn total(&self) -> Fx64;
    /// Λ(t) for t ∈ [0, T].
    fn cumulative(&self, t: Fx64) -> Fx64;
    /// Λ⁻¹(s) for s ∈ [0, Λ(T)): the event time of cumulative unit-rate time s.
    fn inverse(&self, s: Fx64) -> Fx64;
}

/// λ(t) = rate on [0, T].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstantRate {
    rate: Fx64,
    horizon: Fx64,
}

impl ConstantRate {
    /// Rate ≥ 0 per unit time, horizon T > 0.
    pub fn new(rate: Fx64, horizon: Fx64) -> Result<ConstantRate, EngineError> {
        if rate < Fx64::ZERO || horizon <= Fx64::ZERO {
            return Err(EngineError::BadParameter);
        }
        Ok(ConstantRate { rate, horizon })
    }
}

impl Intensity for ConstantRate {
    fn total(&self) -> Fx64 {
        self.rate.mul(self.horizon)
    }

    fn cumulative(&self, t: Fx64) -> Fx64 {
        self.rate.mul(t)
    }

    fn inverse(&self, s: Fx64) -> Fx64 {
        s.div(self.rate)
    }
}

/// Piecewise-constant rate: segment i starts at `starts[i]` with rate `rates[i]` and ends at the
/// next start (the last one at T).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiecewiseConstant {
    starts: Vec<Fx64>,
    rates: Vec<Fx64>,
    cum: Vec<Fx64>,
    total: Fx64,
}

impl PiecewiseConstant {
    /// `segments` = (start, rate) with the first start at 0, strictly increasing starts below the
    /// horizon, rates ≥ 0.
    pub fn new(segments: &[(Fx64, Fx64)], horizon: Fx64) -> Result<PiecewiseConstant, EngineError> {
        let first = segments.first().ok_or(EngineError::BadShape)?;
        let increasing = segments.windows(2).all(|w| matches!(w, [a, b] if a.0 < b.0));
        let last_start = segments.last().map_or(Fx64::ZERO, |s| s.0);
        if first.0 != Fx64::ZERO || !increasing || last_start >= horizon || segments.iter().any(|s| s.1 < Fx64::ZERO) {
            return Err(EngineError::BadParameter);
        }
        let mut cum = Vec::with_capacity(segments.len());
        let mut acc = Fx64::ZERO;
        for (i, (start, rate)) in segments.iter().enumerate() {
            cum.push(acc);
            let end = segments.get(i + 1).map_or(horizon, |s| s.0);
            acc = acc.add(rate.mul(end.sub(*start)));
        }
        Ok(PiecewiseConstant {
            starts: segments.iter().map(|s| s.0).collect(),
            rates: segments.iter().map(|s| s.1).collect(),
            cum,
            total: acc,
        })
    }

    fn segment_at_time(&self, t: Fx64) -> usize {
        self.starts.partition_point(|s| *s <= t).saturating_sub(1)
    }
}

impl Intensity for PiecewiseConstant {
    fn total(&self) -> Fx64 {
        self.total
    }

    fn cumulative(&self, t: Fx64) -> Fx64 {
        let i = self.segment_at_time(t);
        let (start, rate, cum) = (self.starts[i], self.rates[i], self.cum[i]);
        cum.add(rate.mul(t.sub(start)))
    }

    /// The last segment with Λ(start) ≤ s; it has a positive rate whenever s < Λ(T), since a
    /// zero-rate segment shares its cumulative value with the next one.
    fn inverse(&self, s: Fx64) -> Fx64 {
        let i = self.cum.partition_point(|c| *c <= s).saturating_sub(1);
        let (start, rate, cum) = (self.starts[i], self.rates[i], self.cum[i]);
        if rate <= Fx64::ZERO {
            return start;
        }
        start.add(s.sub(cum).div(rate))
    }
}

/// λ(t) = r for t ≤ t_s, then r · exp(−(t − t_s)/τ) up to T (GEO-08 §2: injection, then
/// relaxation after shut-in; Mignan et al. 2017, Eq. 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstantThenDecay {
    rate: Fx64,
    switch: Fx64,
    tau: Fx64,
    horizon: Fx64,
    at_switch: Fx64,
    rate_tau: Fx64,
}

impl ConstantThenDecay {
    /// Rate r > 0, switch time 0 ≤ t_s ≤ T, relaxation time τ > 0, horizon T > 0.
    pub fn new(rate: Fx64, switch: Fx64, tau: Fx64, horizon: Fx64) -> Result<ConstantThenDecay, EngineError> {
        if rate <= Fx64::ZERO || tau <= Fx64::ZERO || switch < Fx64::ZERO || switch > horizon {
            return Err(EngineError::BadParameter);
        }
        Ok(ConstantThenDecay { rate, switch, tau, horizon, at_switch: rate.mul(switch), rate_tau: rate.mul(tau) })
    }

    /// Λ(t_s).
    #[must_use]
    pub fn at_switch(&self) -> Fx64 {
        self.at_switch
    }
}

impl Intensity for ConstantThenDecay {
    fn total(&self) -> Fx64 {
        self.cumulative(self.horizon)
    }

    fn cumulative(&self, t: Fx64) -> Fx64 {
        if t <= self.switch {
            return self.rate.mul(t);
        }
        let decay = trans::exp(t.sub(self.switch).div(self.tau).neg());
        self.at_switch.add(self.rate_tau.mul(Fx64::ONE.sub(decay)))
    }

    /// GEO-08 §13: s / r before the switch, t_s − τ ln(1 − (s − Λ_s)/(r τ)) after.
    fn inverse(&self, s: Fx64) -> Fx64 {
        if s <= self.at_switch {
            return s.div(self.rate);
        }
        let y = Fx64::ONE.sub(s.sub(self.at_switch).div(self.rate_tau));
        if y <= Fx64::ZERO {
            return self.horizon;
        }
        self.switch.sub(self.tau.mul(trans::ln(y)))
    }
}

/// One arrival slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// Slot index, 0-based.
    pub index: u32,
    /// Cumulative unit-rate time s_k.
    pub s: Fx64,
    /// Event time Λ⁻¹(s_k), or `None` when the slot is masked (s_k ≥ Λ(T)).
    pub time: Option<Fx64>,
}

/// The fixed-slot arrival loop of GEO-08 §3.
pub struct ArrivalSlots<I: Intensity> {
    intensity: I,
    total: Fx64,
    cap: u32,
    next: u32,
    s: Fx64,
    last_unmasked: bool,
}

impl<I: Intensity> ArrivalSlots<I> {
    /// `cap` slots over the intensity's horizon.
    pub fn new(intensity: I, cap: u32) -> ArrivalSlots<I> {
        let total = intensity.total();
        ArrivalSlots { intensity, total, cap, next: 0, s: Fx64::ZERO, last_unmasked: false }
    }

    /// The intensity.
    pub fn intensity(&self) -> &I {
        &self.intensity
    }

    /// Next slot (exactly one word), or `None` once all `cap` slots are drawn (no word drawn).
    pub fn next_slot<S: UniformSource + ?Sized>(&mut self, src: &mut S) -> Option<Slot> {
        if self.next >= self.cap {
            return None;
        }
        self.s = self.s.add(unit_exponential(src));
        let time = (self.s < self.total).then(|| self.intensity.inverse(self.s));
        self.last_unmasked = time.is_some();
        let slot = Slot { index: self.next, s: self.s, time };
        self.next += 1;
        Some(slot)
    }

    /// True when every slot was drawn and the last one was still an event: the attempt may have
    /// had more events than `cap` (the TDD's cap was too small for this draw).
    #[must_use]
    pub fn capped(&self) -> bool {
        self.next >= self.cap && self.last_unmasked
    }
}

/// A capped Poisson count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoissonCount {
    /// min(N, cap).
    pub count: u32,
    /// N > cap.
    pub capped: bool,
}

/// N ~ Poisson(mean) as the number of unit-rate arrivals in [0, mean], capped at `cap`. Always
/// draws exactly `cap + 1` words (fixed cost, §9.4).
pub fn poisson_capped<S: UniformSource + ?Sized>(mean: Fx64, cap: u32, src: &mut S) -> PoissonCount {
    let mut s = Fx64::ZERO;
    let mut n = 0u32;
    for _ in 0..=cap {
        s = s.add(unit_exponential(src));
        if s <= mean {
            n += 1;
        }
    }
    PoissonCount { count: n.min(cap), capped: n > cap }
}

/// Exponential mark of the given mean: mean · (−ln u), one word.
pub fn exponential_mark<S: UniformSource + ?Sized>(mean: Fx64, src: &mut S) -> Fx64 {
    mean.mul(unit_exponential(src))
}

/// Lognormal mark exp(μ + σ z) from a standard normal z (from `uniform::normal_pair`).
#[must_use]
pub fn lognormal_mark(mu: Fx64, sigma: Fx64, z: Fx64) -> Fx64 {
    trans::exp(mu.add(sigma.mul(z)))
}

/// Pareto law truncated to [x_min, x_max] with tail index α, sampled by inversion:
/// x = x_min (1 − u (1 − r))^(−1/α), r = (x_min / x_max)^α.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TruncatedPareto {
    x_min: Fx64,
    alpha: Fx64,
    one_minus_r: Fx64,
}

impl TruncatedPareto {
    /// 0 < x_min < x_max, α > 0.
    pub fn new(x_min: Fx64, x_max: Fx64, alpha: Fx64) -> Result<TruncatedPareto, EngineError> {
        if x_min <= Fx64::ZERO || x_max <= x_min || alpha <= Fx64::ZERO {
            return Err(EngineError::BadParameter);
        }
        let r = trans::exp(alpha.mul(trans::ln(x_min.div(x_max))));
        Ok(TruncatedPareto { x_min, alpha, one_minus_r: Fx64::ONE.sub(r) })
    }

    /// The value at uniform u ∈ [0, 1).
    #[must_use]
    pub fn sample(&self, u: Fx64) -> Fx64 {
        let y = Fx64::ONE.sub(u.mul(self.one_minus_r));
        self.x_min.mul(trans::exp(trans::ln(y).div(self.alpha).neg()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{CheckpointWriter, trace_digest};
    use crate::uniform::unit_closed_open;
    use proptest::prelude::*;
    use swanomaly_prng::Prng;

    fn fx(n: i64, d: i64) -> Fx64 {
        Fx64::from_ratio(n, d)
    }

    #[test]
    fn poisson_count_moments() {
        // Poisson(10): mean 10 and variance 10 within four standard errors over 4,000 draws.
        let mut src = Prng::substream(&[4; 32], 1);
        let n = 4_000i64;
        let (mut sum, mut sum_sq) = (0i64, 0i64);
        for _ in 0..n {
            let c = poisson_capped(Fx64::from_int(10), 64, &mut src);
            assert!(!c.capped);
            sum += i64::from(c.count);
            sum_sq += i64::from(c.count) * i64::from(c.count);
        }
        assert!((sum - 10 * n).abs() <= n / 5, "mean {sum}/{n}");
        let var_n2 = n * sum_sq - sum * sum;
        assert!(var_n2 >= 9 * n * n && var_n2 <= 11 * n * n, "variance {var_n2}/{}", n * n);
        let tiny = poisson_capped(Fx64::from_int(100), 8, &mut src);
        assert_eq!(tiny, PoissonCount { count: 8, capped: true });
    }

    #[test]
    fn constant_rate_slot_counts_are_poisson() {
        let rate = ConstantRate::new(fx(5, 2), Fx64::from_int(8)).unwrap();
        assert_eq!(rate.total(), Fx64::from_int(20));
        let mut src = Prng::substream(&[7; 32], 1);
        let runs = 2_000i64;
        let mut sum = 0i64;
        for _ in 0..runs {
            let mut slots = ArrivalSlots::new(rate, 64);
            let mut count = 0;
            while let Some(slot) = slots.next_slot(&mut src) {
                count += i64::from(slot.time.is_some());
            }
            assert!(!slots.capped());
            sum += count;
        }
        // Mean 20, standard error 0.1: within 0.4.
        assert!((sum - 20 * runs).abs() <= 2 * runs / 5, "{sum}");
    }

    #[test]
    fn decay_share_after_switch_matches_the_intensity() {
        // Expected share of events after the switch = (Λ(T) − Λ(t_s)) / Λ(T).
        let model =
            ConstantThenDecay::new(Fx64::from_int(40), Fx64::from_int(5), Fx64::from_int(1), Fx64::from_int(16))
                .unwrap();
        let expected = model.total().sub(model.at_switch()).div(model.total());
        let mut src = Prng::substream(&[3; 32], 1);
        let (mut after, mut all) = (0i64, 0i64);
        for _ in 0..400 {
            let mut slots = ArrivalSlots::new(model, 512);
            while let Some(slot) = slots.next_slot(&mut src) {
                if let Some(t) = slot.time {
                    all += 1;
                    after += i64::from(t > Fx64::from_int(5));
                }
            }
        }
        let share = Fx64::from_ratio(after, all);
        assert!(share.sub(expected).abs() < fx(1, 100), "{share:?} vs {expected:?}");
    }

    #[test]
    fn piecewise_rejects_bad_segments() {
        let h = Fx64::from_int(10);
        assert!(PiecewiseConstant::new(&[], h).is_err());
        assert!(PiecewiseConstant::new(&[(Fx64::ONE, Fx64::ONE)], h).is_err());
        assert!(PiecewiseConstant::new(&[(Fx64::ZERO, Fx64::ONE), (Fx64::ZERO, Fx64::ONE)], h).is_err());
        assert!(PiecewiseConstant::new(&[(Fx64::ZERO, Fx64::ONE.neg())], h).is_err());
        let p = PiecewiseConstant::new(&[(Fx64::ZERO, Fx64::ONE), (Fx64::from_int(2), Fx64::ZERO)], h).unwrap();
        assert_eq!(p.total(), Fx64::from_int(2));
        assert_eq!(p.inverse(Fx64::ONE), Fx64::ONE);
    }

    #[test]
    fn truncated_pareto_stays_in_range() {
        let law = TruncatedPareto::new(fx(1, 100), Fx64::ONE, fx(3, 2)).unwrap();
        assert!(law.sample(Fx64::ZERO).sub(fx(1, 100)).abs() <= Fx64::from_raw(4));
        let top = law.sample(Fx64::from_raw(0xFFFF_FFFF));
        assert!(top <= Fx64::ONE.add(fx(1, 1_000)) && top > fx(9, 10), "{top:?}");
        let mut src = Prng::substream(&[1; 32], 2);
        for _ in 0..1_000 {
            let x = law.sample(unit_closed_open(src.next_u32()));
            assert!(x >= fx(1, 100).sub(Fx64::from_raw(4)) && x <= Fx64::ONE.add(fx(1, 1_000)));
        }
        assert!(TruncatedPareto::new(Fx64::ONE, Fx64::ONE, Fx64::ONE).is_err());
        let ln = lognormal_mark(Fx64::ZERO, Fx64::ONE, Fx64::ZERO);
        assert!(ln.sub(Fx64::ONE).abs() < Fx64::from_raw(16));
        let e = exponential_mark(Fx64::from_int(2), &mut src);
        assert!(e >= Fx64::ZERO);
    }

    /// GEO-08-shaped scenario: 2,048 slots, 64 checkpoints of (index, events, last s, last time).
    fn scenario_digest(seed: &[u8; 32]) -> [u8; 32] {
        let model = ConstantThenDecay::new(Fx64::from_int(150), fx(11, 2), fx(9, 8), Fx64::from_int(16)).unwrap();
        let mut slots = ArrivalSlots::new(model, 2_048);
        let mut src = Prng::substream(seed, 1);
        let mut cps = Vec::new();
        let mut events = 0u32;
        let mut last = Fx64::ZERO;
        while let Some(slot) = slots.next_slot(&mut src) {
            if let Some(t) = slot.time {
                events += 1;
                last = t;
            }
            if (slot.index + 1) % 32 == 0 {
                let mut w = CheckpointWriter::new();
                w.u32(slot.index).u32(events).fx64(slot.s).fx64(last);
                cps.push(w.finish().unwrap());
            }
        }
        assert_eq!(cps.len(), 64);
        trace_digest(&cps)
    }

    #[test]
    fn same_seed_same_trace() {
        let a = scenario_digest(&[11; 32]);
        assert_eq!(a, scenario_digest(&[11; 32]));
        // Pinned regression vector.
        assert_eq!(hex::encode(a), "b272b6ae7e8efbfc28c17e92ec4a476b6a1f9b5b7d4961a25be67d466de9c88b");
        assert_ne!(a, scenario_digest(&[12; 32]));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn arrivals_are_ordered_inside_the_horizon_and_masked_at_the_end(seed in any::<[u8; 32]>(), rate in 1i32..200) {
            let horizon = Fx64::from_int(16);
            let segs = [(Fx64::ZERO, Fx64::from_int(rate)), (Fx64::from_int(4), Fx64::ZERO), (Fx64::from_int(9), fx(i64::from(rate), 3))];
            let model = PiecewiseConstant::new(&segs, horizon).unwrap();
            let mut slots = ArrivalSlots::new(model, 2_048);
            let mut src = Prng::substream(&seed, 1);
            let (mut prev, mut masked) = (Fx64::ZERO, false);
            let mut drawn = 0;
            while let Some(slot) = slots.next_slot(&mut src) {
                drawn += 1;
                match slot.time {
                    Some(t) => {
                        prop_assert!(!masked, "an event after a masked slot");
                        prop_assert!(t >= prev && t <= horizon);
                        prop_assert!(t < Fx64::from_int(4) || t >= Fx64::from_int(9).sub(Fx64::from_raw(1 << 8)));
                        prev = t;
                    }
                    None => masked = true,
                }
            }
            prop_assert_eq!(drawn, 2_048);
        }

        #[test]
        fn inverse_undoes_cumulative(t_milli in 0i64..16_000) {
            let t = fx(t_milli, 1_000);
            let decay = ConstantThenDecay::new(Fx64::from_int(30), Fx64::from_int(5), fx(3, 2), Fx64::from_int(16)).unwrap();
            let back = decay.inverse(decay.cumulative(t));
            // ln and exp are accurate to a few ulp; the decay tail flattens Λ, so allow 10⁻⁴.
            prop_assert!(back.sub(t).abs() < fx(1, 10_000), "{:?} -> {:?}", t, back);
            let segs = [(Fx64::ZERO, Fx64::from_int(3)), (Fx64::from_int(7), Fx64::ONE)];
            let pw = PiecewiseConstant::new(&segs, Fx64::from_int(16)).unwrap();
            let back = pw.inverse(pw.cumulative(t));
            prop_assert!(back.sub(t).abs() <= Fx64::from_raw(4));
        }
    }
}
