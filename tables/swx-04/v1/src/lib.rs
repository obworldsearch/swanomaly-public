//! # SWX-04 v1 — Ionospheric blackout (reference simulator)
//!
//! Implements an internal working paper, signed by
//! delegation (ADR 0055): D-region absorption by solar flares (D-RAP, NOAA SWPC 2010) driven by a
//! Poisson flare process with a truncated power-law peak flux (Veronig et al. 2002; NOAA R scale),
//! on the shared marked-Poisson engine `swanomaly_engines::poisson` (ADR 0057). Devnet only.
//!
//! - Window (TDD §3, row 18): 32 days at 2,000 flares ≥ M1 per 11-year cycle (8,000/16,071 per day),
//!   64 arrival slots (substream 1), one peak-flux uniform per slot (substream 2).
//! - Flux: F/Fmin truncated Pareto on [1, 239] with survival index α − 1 = 1.11 (Fmin = 10⁻⁵,
//!   Fmax = 2.39 × 10⁻³ W m⁻²); L = log₁₀ F.
//! - Per flare: HAF₀ = 10 L + 65 MHz; cap fraction a = [1 − (10/HAF₀)^(4/3)]/2; duration D = D-RAP
//!   recovery time at the peak flux; exposure e = a D.
//! - S (TDD §5): Σ e over the flares of the window, Q32.32 (fraction of the Earth × minutes).
//! - Robustness (TDD §7): the engines' `Shift` on every word of substreams 1 and 2 (per slot: the
//!   arrival word, then the flux word), ε = 10⁻³.

#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDD's mathematical notation")]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

pub mod calibration;

use swanomaly_engines::poisson::{ArrivalSlots, ConstantRate, TruncatedPareto};
use swanomaly_engines::trace::CheckpointWriter;
use swanomaly_engines::uniform::{Perturbation, PerturbationKind, UniformSource, unit_closed_open};
use swanomaly_fixmath::trans::{cos, exp, ln};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::params::DESCRIPTOR_MAX;
use swanomaly_prng::Prng;
use swanomaly_tsf::{Dynamics, NoTrace, Outcome, SimError, Simulator, TraceSink};

/// The 1,000 golden vectors of this version (§9.8).
pub const GOLDEN_V1: &str = include_str!("../golden/v1.json");

/// Flare slots (TDD §3).
pub const SLOTS: usize = 64;
/// Window length in days (TDD row 18, adopted proposal).
pub const WINDOW_DAYS: i32 = 32;
/// Checkpoints: one every 12 h.
pub const CHECKPOINTS: usize = 64;
/// Checkpoint size (TDD §3).
pub const CHECKPOINT_BYTES: usize = 23;
/// Shift size ε = 10⁻³ (TDD row 30, shared default adopted), Q32.32.
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(4_294_967);

/// Flare rate per day: 2,000 per cycle of 11 × 365.25 days (NOAA R scale, row 12).
#[must_use]
pub fn rate_per_day() -> Fx64 {
    Fx64::from_ratio(8_000, 16_071)
}

/// The flux law of F/Fmin: Pareto on [1, Fmax/Fmin = 239] with index α − 1 = 1.11 (rows 13, 15, 17).
fn flux_law() -> Result<TruncatedPareto, SimError> {
    TruncatedPareto::new(Fx64::ONE, Fx64::from_int(239), Fx64::from_ratio(111, 100)).map_err(|_| SimError::Unsupported)
}

/// One flare's quantities.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Flare {
    /// Time in days, Q32.32.
    pub t: i64,
    /// log₁₀ F, Q32.32.
    pub l: i64,
    /// Cap fraction a, Q32.32.
    pub a: i64,
    /// Duration D in minutes, Q32.32.
    pub d: i64,
    /// Exposure e = a D, Q32.32.
    pub e: i64,
}

/// HAF₀ = 10 L + 65 MHz (D-RAP).
#[must_use]
pub fn haf(l: Fx64) -> Fx64 {
    l.mul_int(10).add(Fx64::from_int(65))
}

/// cos χ_max = (10 / HAF₀)^(4/3).
fn cos_chi_max(l: Fx64) -> Fx64 {
    exp(ln(Fx64::from_int(10).div(haf(l))).mul(Fx64::from_ratio(4, 3)))
}

/// D-RAP recovery time in minutes at L = log₁₀ F: 32.19 L² + 323.45 L + 837.2 for L ≤ −3.3,
/// 100 L + 450 above.
#[must_use]
pub fn recovery_minutes(l: Fx64) -> Fx64 {
    if l <= Fx64::from_ratio(-33, 10) {
        Fx64::from_ratio(3_219, 100)
            .mul(l.mul(l))
            .add(Fx64::from_ratio(32_345, 100).mul(l))
            .add(Fx64::from_ratio(8_372, 10))
    } else {
        l.mul_int(100).add(Fx64::from_int(450))
    }
}

/// The flare of peak flux F = Fmin · x at time t.
#[must_use]
#[allow(clippy::many_single_char_names, reason = "the TDD's symbols L, a, D, e")]
pub fn flare(t: Fx64, x: Fx64) -> Flare {
    // L = −5 + ln x / ln 10.
    let l = Fx64::from_int(-5).add(ln(x).div(ln(Fx64::from_int(10))));
    let a = Fx64::ONE.sub(cos_chi_max(l)).div_int(2).max(Fx64::ZERO);
    let d = recovery_minutes(l);
    Flare { t: t.raw(), l: l.raw(), a: a.raw(), d: d.raw(), e: a.mul(d).raw() }
}

/// arccos(c) / (π/2) for c ∈ [0, 1], by 40 bisection steps on cos over [0, π/2].
fn acos_share(c: Fx64) -> Fx64 {
    let (mut lo, mut hi) = (Fx64::ZERO, Fx64::HALF_PI);
    for _ in 0..40 {
        let mid = Fx64::from_raw(lo.raw() + (hi.raw() - lo.raw()) / 2);
        if cos(mid) > c {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Fx64::from_raw(lo.raw() + (hi.raw() - lo.raw()) / 2).div(Fx64::HALF_PI)
}

/// The window summary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    /// S = Σ e, Q32.32.
    pub s: i64,
    /// Flares in the window.
    pub flares: u32,
    /// Flares ≥ X1 (L ≥ −4).
    pub large: u32,
    /// Largest cap fraction.
    pub max_a: i64,
    /// Σ D, minutes.
    pub sum_d: i64,
    /// The flare with the largest exposure (earliest on ties).
    pub top: Flare,
}

/// One window; `visit` sees every flare in time order (validation).
pub fn simulate(
    seed: &[u8; 32],
    perturb: Option<(u16, Fx64)>,
    mut out: Option<&mut Outcome<CHECKPOINTS>>,
    visit: &mut dyn FnMut(&Flare),
) -> Result<Summary, SimError> {
    let law = flux_law()?;
    let intensity =
        ConstantRate::new(rate_per_day(), Fx64::from_int(WINDOW_DAYS)).map_err(|_| SimError::Unsupported)?;
    let mut slots = ArrivalSlots::new(intensity, u32::try_from(SLOTS).unwrap_or(0));
    let (mut s1, mut s2) = (Prng::substream(seed, 1), Prng::substream(seed, 2));
    let pert = match perturb {
        Some((j, eps)) => {
            Some(Perturbation::new(seed, j, eps, PerturbationKind::Shift).map_err(|_| SimError::Unsupported)?)
        }
        None => None,
    };
    let mut flares = [Flare::default(); SLOTS];
    let mut count = 0usize;
    for _ in 0..SLOTS {
        let (slot, u) = match &pert {
            None => (slots.next_slot(&mut s1), unit_closed_open(s2.next_word())),
            Some(p) => (slots.next_slot(&mut p.wrap(&mut s1)), unit_closed_open(p.wrap(&mut s2).next_word())),
        };
        if let Some(t) = slot.and_then(|s| s.time) {
            flares[count] = flare(t, law.sample(u));
            count += 1;
        }
    }
    let mut sum = Summary::default();
    let mut next = 0usize;
    for k in 0..CHECKPOINTS {
        // Checkpoint k at (k + 1) × 12 h = (k + 1)/2 days.
        let until = Fx64::from_ratio(i64::try_from(k).unwrap_or(0) + 1, 2).raw();
        while next < count && flares[next].t < until {
            let f = flares[next];
            visit(&f);
            sum.s += f.e;
            sum.flares += 1;
            sum.large += u32::from(f.l >= Fx64::from_int(-4).raw());
            sum.max_a = sum.max_a.max(f.a);
            sum.sum_d += f.d;
            if f.e > sum.top.e {
                sum.top = f;
            }
            next += 1;
        }
        if let Some(o) = out.as_deref_mut() {
            let minutes = Fx64::from_raw(sum.top.t).mul_int(1_440).floor_int();
            o.checkpoints[k] = CheckpointWriter::new()
                .u8(u8::try_from(k).unwrap_or(u8::MAX))
                .u8(u8::try_from(sum.flares).unwrap_or(u8::MAX))
                .i64(sum.s)
                .fx32(Fx64::from_raw(sum.top.e).to_fx32())
                .u32(u32::try_from(minutes).unwrap_or(0))
                .fx32(Fx64::from_raw(sum.top.l).to_fx32())
                .u8(u8::try_from(sum.large).unwrap_or(u8::MAX))
                .finish()?;
        }
    }
    Ok(sum)
}

/// The six descriptor dimensions of TDD §6.
#[must_use]
pub fn descriptor(sum: &Summary) -> [Fx32; DESCRIPTOR_MAX] {
    use calibration::{MU_S, S_S};
    let mut d = [Fx32::ZERO; DESCRIPTOR_MAX];
    d[0] = swanomaly_engines::magnitude(Fx64::from_raw(sum.s), MU_S, S_S);
    d[1] = Fx64::from_raw(sum.max_a).mul_int(2).min(Fx64::ONE).to_fx32();
    d[2] = Fx64::from_raw(sum.sum_d).div_int(1_440).min(Fx64::ONE).to_fx32();
    // χ_max of the largest cap (the largest a): arccos((10/HAF₀)^(4/3)) / 90°.
    let c = Fx64::ONE.sub(Fx64::from_raw(sum.max_a).mul_int(2));
    d[3] = if sum.flares == 0 { Fx32::ZERO } else { acos_share(Fx64::clamp(c, Fx64::ZERO, Fx64::ONE)).to_fx32() };
    d[4] = Fx64::from_ratio(i64::from(sum.large), 16).min(Fx64::ONE).to_fx32();
    d[5] = Fx64::from_raw(sum.top.t).div_int(i64::from(WINDOW_DAYS)).to_fx32();
    d
}

fn finish(sum: &Summary, out: &mut Outcome<CHECKPOINTS>) {
    out.extreme_s = Fx64::from_raw(sum.s);
    out.descriptor = descriptor(sum);
}

/// The SWX-04 v1 reference simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Swx04;

impl Simulator<CHECKPOINTS> for Swx04 {
    const TABLE_ID: u32 = 9_004;
    const VERSION: u32 = 1;
    const DESCRIPTOR_LEN: usize = 6;
    /// TDD §7.1: noise-driven (Poisson flares, static D-RAP map).
    const DYNAMICS: Dynamics = Dynamics::NoiseDriven;

    fn run(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        Self::run_traced(seed, out, &mut NoTrace)
    }

    fn run_traced(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>, _sink: &mut dyn TraceSink) -> Result<(), SimError> {
        let sum = simulate(seed, None, Some(out), &mut |_| {})?;
        finish(&sum, out);
        Ok(())
    }

    fn run_perturbed(seed: &[u8; 32], k: u16, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        run_perturbed_with(seed, k, EPS_ROBUST, out)
    }
}

/// Robustness variant `k` (1 to 8) with shift size `eps` (research: the first pass).
pub fn run_perturbed_with(seed: &[u8; 32], k: u16, eps: Fx64, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
    if !(1..=8).contains(&k) {
        return Err(SimError::Unsupported);
    }
    let sum = simulate(seed, Some((k, eps)), Some(out), &mut |_| {})?;
    finish(&sum, out);
    Ok(())
}

/// Calibration statistics of one attempt: S.
pub fn run_stats(seed: &[u8; 32]) -> Result<[i64; 1], SimError> {
    Ok([simulate(seed, None, None, &mut |_| {})?.s])
}

#[cfg(test)]
mod tests;
