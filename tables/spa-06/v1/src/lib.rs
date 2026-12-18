//! # SPA-06 v1 — Largest flare of a driven stellar energy store (reference simulator)
//!
//! Implements an internal working paper, signed by
//! delegation (ADR 0055); devnet only until the whole §2 check list passes (ADR 0055 §2, ADR 0072).
//!
//! - Model (TDD §2; Wheatland 2008, 2009) with δ = 0: the free energy Ē (in units of E_c) grows
//!   linearly and drops by flares; flare rate r̄ (1 − Ē^(1−γ))/(γ − 1), size density ∝ ΔE^(−γ) on
//!   [E_c, E].
//! - Sampler (§3): thinning at the bound r̄/(γ − 1) (Lewis & Shedler 1979), 8,192 candidate slots,
//!   always iterated in full, masked beyond the run length T.
//! - Calibrations (rows 14–19, decision sheet batch 7): γ = 1.8, E_c = 10³⁰ erg, ⟨E⟩ = 10³⁵ erg
//!   (r̄ = 0.02, Eq. 38), T = 1,000 years, the time unit from the rate of flares ≥ 10³⁴ erg, once
//!   per 800 years (`time_unit_calibration`).
//! - S (§5): log₁₀ of the largest flare energy in erg, Q16.16.
//!
//! Integers and fixed point only. Points the TDD leaves open are fixed here and listed in
//! `README.md` for the reviewer.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDD's mathematical notation")]
#![allow(clippy::many_single_char_names, reason = "variables follow the TDD notation (e, t, u)")]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "slots are at most 8,192; checkpoint times and energies are non-negative and bounded"
)]

extern crate alloc;

pub mod calibration;

use swanomaly_engines::trace::CheckpointWriter;
use swanomaly_engines::uniform::{self, Perturbation, PerturbationKind, UniformSource};
use swanomaly_fixmath::trans::{exp, ln, log2, tanh};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::params::DESCRIPTOR_MAX;
use swanomaly_prng::Prng;
use swanomaly_tsf::{Checkpoint, Dynamics, NoTrace, Outcome, SimError, Simulator, StepBudget, TraceSink};

/// The 1,000 golden vectors of this version (§9.8).
pub const GOLDEN_V1: &str = include_str!("../golden/v1.json");

/// Table id of SPA-06 (family SPA = 8, sigil 6).
pub const TABLE_ID: u32 = 8_006;
/// Candidate slots per attempt (row 19).
pub const SLOTS: u32 = 8_192;
/// Checkpoints per attempt.
pub const CHECKPOINTS: usize = 64;
/// Checkpoint size (TDD §3).
pub const CHECKPOINT_BYTES: usize = 31;
/// Run length in years (row 18).
pub const YEARS: i64 = 1_000;
/// log₁₀ E_c in erg (row 15).
pub const LOG10_EC: i64 = 30;
/// The run length T in model time units E_c/β₀ (row 17; `time_unit_calibration`), Q32.32 raw.
pub const RUN_TIME: Fx64 = Fx64::from_raw(399_980_243_685_872);
/// Robustness size ε (row 33): the shared default divided by 2^12, the first halving that keeps
/// 50–95 % of the events at 8 bits (README, "Robustness size"), Q32.32 raw.
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(15_134);
/// The shared default 0.05 × σ of a uniform: 0.05/√12, Q32.32 raw.
pub const EPS_SHARED_DEFAULT: i64 = 61_992_513;
/// log₁₀ 2 in Q32.32, rounded to nearest.
const LOG10_2: Fx64 = Fx64::from_raw(1_292_913_986);
/// ln 10 in Q32.32, rounded to nearest.
const LN_10: Fx64 = Fx64::from_raw(9_889_527_671);

/// What the thinning loop needs from a jump process: the mean gap between candidates, the chance
/// that a candidate at energy `e` is a jump, and the size of that jump from one uniform.
pub trait JumpLaw {
    /// Candidate gap from a unit exponential.
    fn gap(&self, unit_exponential: Fx64) -> Fx64;
    /// Acceptance probability at energy `e`.
    fn acceptance(&self, e: Fx64) -> Fx64;
    /// Jump size at energy `e` from the uniform `u` ∈ [0, 1).
    fn size(&self, e: Fx64, u: Fx64) -> Fx64;
}

/// The δ = 0 power law of the table: rate r̄ (1 − Ē^(1−γ))/(γ − 1), sizes from Eq. 37.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerLaw {
    /// 1 − γ (negative).
    pub one_minus_gamma: Fx64,
    /// −1/(γ − 1).
    pub exponent: Fx64,
    /// 1/λ_max = (γ − 1)/r̄: the mean candidate gap.
    pub mean_gap: Fx64,
    /// ⟨Ē⟩ of Eq. 38, the start (rows 13, 20).
    pub start: Fx64,
}

impl PowerLaw {
    /// The calibrated law: γ = 1.8, r̄ = 0.02, ⟨Ē⟩ = 10⁵ (rows 14–16). 1 − γ = −0.8,
    /// −1/(γ − 1) = −1.25, (γ − 1)/r̄ = 40.
    pub const TABLE: PowerLaw = PowerLaw {
        one_minus_gamma: Fx64::from_raw(-3_435_973_837),
        exponent: Fx64::from_raw(-5 << 30),
        mean_gap: Fx64::from_int(40),
        start: Fx64::from_int(100_000),
    };
    /// The published case γ = 1.5, r̄ = 0.02, ⟨Ē⟩ = 625 (validation 2): (γ − 1)/r̄ = 25.
    pub const PUBLISHED: PowerLaw = PowerLaw {
        one_minus_gamma: Fx64::from_raw(-1 << 31),
        exponent: Fx64::from_int(-2),
        mean_gap: Fx64::from_int(25),
        start: Fx64::from_int(625),
    };

    /// Ē^(1−γ), for Ē ≥ 1.
    fn tail(&self, e: Fx64) -> Fx64 {
        exp(self.one_minus_gamma.mul(ln(e)))
    }
}

impl JumpLaw for PowerLaw {
    fn gap(&self, unit_exponential: Fx64) -> Fx64 {
        self.mean_gap.mul(unit_exponential)
    }

    fn acceptance(&self, e: Fx64) -> Fx64 {
        if e < Fx64::ONE { Fx64::ZERO } else { Fx64::ONE.sub(self.tail(e)) }
    }

    /// Eq. 37: [1 − u (1 − Ē^(1−γ))]^(−1/(γ−1)), at most Ē.
    fn size(&self, e: Fx64, u: Fx64) -> Fx64 {
        let base = Fx64::ONE.sub(u.mul(Fx64::ONE.sub(self.tail(e))));
        exp(self.exponent.mul(ln(base))).min(e)
    }
}

/// One accepted jump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jump {
    /// Its time, model units.
    pub time: Fx64,
    /// Energy just before.
    pub before: Fx64,
    /// Energy released.
    pub size: Fx64,
}

/// The driven store: the time and energy of the last candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Store {
    /// Time, model units.
    pub time: Fx64,
    /// Energy just after the last candidate.
    pub energy: Fx64,
}

impl Store {
    /// Time 0 at the energy `energy`.
    #[must_use]
    pub const fn at(energy: Fx64) -> Store {
        Store { time: Fx64::ZERO, energy }
    }

    /// The energy at a later time without a jump between (β₀ = 1).
    #[must_use]
    pub fn energy_at(&self, time: Fx64) -> Fx64 {
        self.energy.add(time.sub(self.time))
    }

    /// Advances to the next candidate (`gap` from the first word, then the acceptance and size
    /// words, drawn whatever happens) and returns the jump when it is accepted.
    pub fn candidate<L: JumpLaw, A: UniformSource, B: UniformSource, C: UniformSource>(
        &mut self,
        law: &L,
        gaps: &mut A,
        accepts: &mut B,
        sizes: &mut C,
    ) -> Candidate {
        let gap = law.gap(uniform::unit_exponential(gaps));
        let accept = uniform::unit_closed_open(accepts.next_word());
        let u = uniform::unit_closed_open(sizes.next_word());
        let time = self.time.add(gap);
        Candidate { time, accept, u }
    }

    /// Applies a candidate: the energy grows to its time, then drops if it is accepted.
    pub fn apply<L: JumpLaw>(&mut self, law: &L, c: &Candidate) -> Option<Jump> {
        let before = self.energy_at(c.time);
        (self.time, self.energy) = (c.time, before);
        if c.accept >= law.acceptance(before) {
            return None;
        }
        let size = law.size(before, c.u);
        self.energy = before.sub(size);
        Some(Jump { time: c.time, before, size })
    }
}

/// A drawn candidate, not yet applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// Its time.
    pub time: Fx64,
    /// Acceptance uniform.
    pub accept: Fx64,
    /// Size uniform.
    pub u: Fx64,
}

/// log₁₀ of a flare energy in erg from its size in units of E_c, floored to Q16.16 (as Q32.32).
#[must_use]
pub fn log10_erg(size: Fx64) -> Fx64 {
    if size <= Fx64::ZERO {
        return Fx64::ZERO;
    }
    let v = Fx64::from_int(LOG10_EC as i32).add(log2(size).mul(LOG10_2));
    Fx64::from_raw((v.raw() >> 16) << 16)
}

/// The run so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct History {
    /// The store.
    pub store: Store,
    /// Accepted flares within T.
    pub flares: u32,
    /// The largest flare (size 0 when none yet).
    pub largest: Jump,
    /// Waiting time before it (since the previous flare, or the start).
    pub largest_wait: Fx64,
    /// Size of the second largest.
    pub second: Fx64,
    /// Time of the last flare.
    pub last_flare: Fx64,
}

impl History {
    /// The start of a run under `law`.
    #[must_use]
    pub const fn start(law: &PowerLaw) -> History {
        History {
            store: Store::at(law.start),
            flares: 0,
            largest: Jump { time: Fx64::ZERO, before: Fx64::ZERO, size: Fx64::ZERO },
            largest_wait: Fx64::ZERO,
            second: Fx64::ZERO,
            last_flare: Fx64::ZERO,
        }
    }

    /// Records one flare; ties keep the earliest.
    pub fn record(&mut self, jump: Jump) {
        self.flares += 1;
        if jump.size > self.largest.size {
            self.second = self.largest.size;
            self.largest = jump;
            self.largest_wait = jump.time.sub(self.last_flare);
        } else if jump.size > self.second {
            self.second = jump.size;
        }
        self.last_flare = jump.time;
    }

    /// S of the run so far.
    #[must_use]
    pub fn score(&self) -> Fx64 {
        log10_erg(self.largest.size)
    }
}

fn checkpoint(index: usize, h: &History, at: Fx64, run: Fx64) -> Result<Checkpoint, SimError> {
    // Time of the largest flare in hours: its share of T times 1,000 years of 8,766 hours.
    let hours = if run > Fx64::ZERO { h.largest.time.div(run).mul_int(YEARS * 8_766).floor_int() } else { 0 };
    let mut w = CheckpointWriter::new();
    w.u8(index as u8)
        .fx64(h.store.energy_at(at))
        .u16(u16::try_from(h.flares).unwrap_or(u16::MAX))
        .fx32(log10_erg(h.largest.size).to_fx32())
        .u32(u32::try_from(hours.max(0)).unwrap_or(u32::MAX))
        .fx32(log10_erg(h.second).to_fx32())
        .fx64(h.largest.before);
    w.finish()
}

fn unit(v: Fx64) -> Fx32 {
    v.clamp(Fx64::ZERO, Fx64::ONE).to_fx32()
}

fn descriptor(h: &History, run: Fx64) -> [Fx32; DESCRIPTOR_MAX] {
    let mut d = [Fx32::ZERO; DESCRIPTOR_MAX];
    let s = h.score();
    let centred = s.sub(calibration::MU_S);
    d[0] = tanh(centred.div(calibration::S_S.mul_int(4))).to_fx32();
    // tanh(ln(w / w̄)/4), w̄ = T / N.
    let mean_wait = run.div_int(i64::from(h.flares.max(1)));
    if h.largest_wait > Fx64::ZERO && mean_wait > Fx64::ZERO {
        d[1] = tanh(ln(h.largest_wait.div(mean_wait).max(Fx64::from_raw(1))).div_int(4)).to_fx32();
    }
    if h.largest.before > Fx64::ZERO {
        d[2] = unit(h.largest.size.div(h.largest.before));
    }
    // Duration ∝ E^0.39 (Maehara et al. 2015): a function of S.
    d[3] = tanh(Fx64::from_ratio(39, 100).mul(centred).mul(LN_10).div_int(4)).to_fx32();
    d[4] = unit(h.largest.time.div(run.max(Fx64::ONE)));
    d[5] = unit(s.sub(log10_erg(h.second)).div_int(2));
    d
}

/// One run of `run` model time units under `law` with 8,192 candidate slots.
pub fn simulate<A: UniformSource, B: UniformSource, C: UniformSource>(
    law: &PowerLaw,
    run: Fx64,
    mut gaps: A,
    mut accepts: B,
    mut sizes: C,
    checkpoints: &mut [Checkpoint],
    sink: &mut dyn TraceSink,
) -> Result<History, SimError> {
    let mut h = History::start(law);
    let mut budget = StepBudget::new(u64::from(SLOTS));
    let mut next = 0usize;
    let boundary = |k: usize| run.mul_int(k as i64 + 1).div_int(CHECKPOINTS as i64);
    for slot in 0..SLOTS {
        budget.charge()?;
        let c = h.store.candidate(law, &mut gaps, &mut accepts, &mut sizes);
        // Checkpoints that fall before this candidate.
        while next < CHECKPOINTS && c.time > boundary(next) {
            if let Some(slot) = checkpoints.get_mut(next) {
                *slot = checkpoint(next, &h, boundary(next), run)?;
            }
            next += 1;
        }
        // Candidates beyond T are drawn and masked.
        if c.time <= run
            && let Some(jump) = h.store.apply(law, &c)
        {
            h.record(jump);
            sink.step(slot, &[jump.before, jump.size]);
        }
    }
    // The slots must cover the run: with 8,192 candidates for a mean of about 2,000 they do.
    if next < CHECKPOINTS && h.store.time < run {
        return Err(SimError::ModelAnomaly);
    }
    while next < CHECKPOINTS {
        if let Some(slot) = checkpoints.get_mut(next) {
            *slot = checkpoint(next, &h, boundary(next), run)?;
        }
        next += 1;
    }
    Ok(h)
}

/// One attempt of the table (tests and research).
pub fn run_attempt(seed: &[u8; 32]) -> Result<History, SimError> {
    simulate(
        &PowerLaw::TABLE,
        RUN_TIME,
        Prng::substream(seed, 1),
        Prng::substream(seed, 2),
        Prng::substream(seed, 3),
        &mut [],
        &mut NoTrace,
    )
}

/// S of one attempt, Q32.32 raw (calibration campaign).
pub fn run_s(seed: &[u8; 32]) -> Result<i64, SimError> {
    run_attempt(seed).map(|h| h.score().raw())
}

fn finish(h: &History, out: &mut Outcome<CHECKPOINTS>) {
    out.extreme_s = h.score();
    out.descriptor = descriptor(h, RUN_TIME);
}

/// Robustness variant k (TDD §7): every uniform of substreams 1 to 3 is shifted by ε times an
/// independent uniform of substream 16 + k, modulo 1, in the order of the draws.
pub fn run_perturbed_with(seed: &[u8; 32], k: u16, eps: Fx64, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
    if !(1..=8).contains(&k) {
        return Err(SimError::Unsupported);
    }
    let p = Perturbation::new(seed, k, eps, PerturbationKind::Shift).map_err(|_| SimError::Unsupported)?;
    let h = simulate(
        &PowerLaw::TABLE,
        RUN_TIME,
        p.wrap(Prng::substream(seed, 1)),
        p.wrap(Prng::substream(seed, 2)),
        p.wrap(Prng::substream(seed, 3)),
        &mut out.checkpoints,
        &mut NoTrace,
    )?;
    finish(&h, out);
    Ok(())
}

fn run_into(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>, sink: &mut dyn TraceSink) -> Result<(), SimError> {
    let h = simulate(
        &PowerLaw::TABLE,
        RUN_TIME,
        Prng::substream(seed, 1),
        Prng::substream(seed, 2),
        Prng::substream(seed, 3),
        &mut out.checkpoints,
        sink,
    )?;
    finish(&h, out);
    Ok(())
}

/// The SPA-06 v1 reference simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spa06;

impl Simulator<CHECKPOINTS> for Spa06 {
    const TABLE_ID: u32 = TABLE_ID;
    const VERSION: u32 = 1;
    const DESCRIPTOR_LEN: usize = 6;
    const DYNAMICS: Dynamics = Dynamics::NoiseDriven;

    fn run(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        run_into(seed, out, &mut NoTrace)
    }

    fn run_traced(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>, sink: &mut dyn TraceSink) -> Result<(), SimError> {
        run_into(seed, out, sink)
    }

    fn run_perturbed(seed: &[u8; 32], k: u16, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        run_perturbed_with(seed, k, EPS_ROBUST, out)
    }
}

#[cfg(test)]
mod tests;
