//! # SWX-01 v2 — Geomagnetic superstorm, O'Brien–McPherron core (reference simulator)
//!
//! Implements an internal working paper, signed by the founder on 2026-12-16 (ADR 0152).
//! It is v1 with one change: the default ring-current core is O'Brien–McPherron (`Core::ObrienMcpherron`, `dst_step_om`) instead of Burton; the
//! Burton step stays as an inactive alternative. **Not yet in the launch set** (the calibration curve in `calibration.rs` is still v1's, to be regenerated).
//!
//! - Model (TDD §2, v2 core `Q = −4.4 (V Bs − 0.49)`, `τ = 2.40 exp(9.74 / (4.69 + V Bs))`): the hourly ring-current equation
//!   `D(n + 1) = (1 − 1/τ) D(n) + Q` for Ey > Ec (v1: Burton, `(1 − aΔt) D(n) + dΔt (Ey − Ec)`), driven by interplanetary CMEs that
//!   arrive as a Poisson process (16.4 per year, Regnault et al. 2020) with independent lognormal
//!   marks (|Bz|min, sheath and obstacle durations, speed; Reiss et al. 2021) and a Lundquist
//!   `J0` southward profile inside the obstacle (Hu et al. 2021). Sheath field zero; the largest
//!   active profile wins where obstacles overlap; no pressure correction.
//! - Discretisation (TDD §3): 8,192 hourly steps from `D(0) = 0`, 64 ICME slots (arrival
//!   gaps by inversion of the cumulative intensity, masked never skipped), 64 checkpoints of 23
//!   bytes, one every 128 h.
//! - Randomness (TDD §4): substream 1 the exponential arrival gaps; substreams 2, 3, 4, 5 the
//!   normals of ln |Bz|min, ln sheath, ln obstacle and ln speed. **Convention (fixed here, the TDD
//!   says "64 normals, Box–Muller"):** slot `k` uses the pair `k / 2` of `normal_pair`, its first
//!   normal when `k` is even and its second when `k` is odd; the pair is drawn at the even slot,
//!   substreams 2 to 5 in that order, after the arrival word of that slot. Every slot draws, masked
//!   or not. Substream 16 + j is the robustness variant j.
//! - S (TDD §5): −min Dst (nT), Q32.32; ties: earliest hour.
//!
//! Every scientific value is quoted from the TDD checklist (§15) with its row. Open rows are
//! marked with their default; row 20 (σ_V) is calibrated by the protocol in `README.md`, written
//! before any result. Fixed point and integers only (§9.4).

#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDD's mathematical notation")]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

pub mod calibration;
mod j0;

use swanomaly_engines::poisson::{ArrivalSlots, ConstantRate, lognormal_mark};
use swanomaly_engines::trace::CheckpointWriter;
use swanomaly_engines::uniform::{Perturbation, PerturbationKind, normal_pair};
use swanomaly_fixmath::trans::{exp, ln};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::params::DESCRIPTOR_MAX;
use swanomaly_prng::Prng;
use swanomaly_tsf::{Dynamics, NoTrace, Outcome, SimError, Simulator, TraceSink};

/// The 1,000 golden vectors of this version (§9.8).
pub const GOLDEN_V2: &str = include_str!("../golden/v2.json");

/// ICME slots per attempt (row 28, adopted default).
pub const SLOTS: usize = 64;
/// Hourly steps per attempt (row 27, adopted default).
pub const HOURS: usize = 8_192;
/// Checkpoints per attempt (§3, row 39).
pub const CHECKPOINTS: usize = 64;
/// Checkpoint size in bytes (§3).
pub const CHECKPOINT_BYTES: usize = 23;
/// Descriptor dimensions (§6).
pub const DESCRIPTOR_LEN: usize = 6;
/// Hours between checkpoints.
const CHECKPOINT_EVERY: usize = HOURS / CHECKPOINTS;

/// Robustness shift size ε in Q0.32 (row 42). Provisional: the shared procedure (README) sets it
/// after the first calibration; until then 0.05 times the standard deviation of a uniform,
/// ε₀ = 0.05/√12 (61,992,268 / 2^32).
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(61_992_268);

/// The speed log-width σ_V (row 20), Q32.32 raw: 0.646795, frozen on 2026-12-16 by the protocol an internal working paper
/// (share of severe storms 0.2050 against the aim 0.205). A free choice inside the data's uncertainty, not a measurement; changing it is a new table version.
pub const SIGMA_V_RAW: i64 = 2_777_964_540;

/// Dst class bounds, nT (row 29).
const INTENSE: i32 = -100;
const SEVERE: i32 = -200;
const GREAT: i32 = -350;
/// End of recovery: first Dst ≥ −10 nT (row 30).
const RECOVERED: i32 = -10;

/// ICME arrival rate per hour: 16.4 per year of 8,766 h (rows 12–13).
fn rate_per_hour() -> Fx64 {
    Fx64::from_ratio(164, 87_660)
}

/// The Burton coefficients of rows 2–4 at Δt = 1 h: 1 − aΔt = 0.8704, dΔt = −5.4 nT per mV/m,
/// Ec = 0.5 mV/m.
const KEEP_NUM: i64 = 8_704;
const KEEP_DEN: i64 = 10_000;
const D_DT_NUM: i64 = 54;
const D_DT_DEN: i64 = 10;
const EC_NUM: i64 = 1;
const EC_DEN: i64 = 2;

/// One ring-current step (TDD §3): `D' = 0.8704 D + dΔt (Ey − Ec)` when `Ey > Ec`, else `0.8704 D`.
#[must_use]
pub fn dst_step(d: Fx64, ey: Fx64) -> Fx64 {
    let keep = d.mul(Fx64::from_ratio(KEEP_NUM, KEEP_DEN));
    let ec = Fx64::from_ratio(EC_NUM, EC_DEN);
    if ey > ec { keep.sub(ey.sub(ec).mul(Fx64::from_ratio(D_DT_NUM, D_DT_DEN))) } else { keep }
}

/// The ring-current core (TDD §2). `Burton` is the table as signed; `ObrienMcpherron` is the alternative core the TDD documents
/// (O'Brien and McPherron 2000: Q = −4.4 (VBs − 0.49) nT/h, τ = 2.40 exp(9.74 / (4.69 + VBs)) h), pressure correction omitted as for
/// Burton. In v2 the default is `ObrienMcpherron` (TDD SWX-01 v2, ADR 0152); `Burton` stays as the inactive alternative.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Core {
    /// The Burton core of rows 2–4 (v1's core, inactive in v2).
    Burton,
    /// The O'Brien–McPherron core of TDD §2 (the v2 core).
    #[default]
    ObrienMcpherron,
}

/// One ring-current step with the chosen core.
#[must_use]
pub fn dst_step_core(core: Core, d: Fx64, ey: Fx64) -> Fx64 {
    match core {
        Core::Burton => dst_step(d, ey),
        Core::ObrienMcpherron => dst_step_om(d, ey),
    }
}

/// One O'Brien–McPherron step at Δt = 1 h: `D' = (1 − 1/τ) D − 4.4 (Ey − 0.49)` when `Ey > 0.49`, else `(1 − 1/τ) D`, with
/// `τ = 2.40 exp(9.74 / (4.69 + Ey))` hours (Ey in mV/m).
#[must_use]
pub fn dst_step_om(d: Fx64, ey: Fx64) -> Fx64 {
    let tau = Fx64::from_ratio(240, 100).mul(exp(Fx64::from_ratio(974, 100).div(Fx64::from_ratio(469, 100).add(ey))));
    let keep = Fx64::ONE.sub(Fx64::ONE.div(tau)).mul(d);
    let ec = Fx64::from_ratio(49, 100);
    if ey > ec { keep.sub(ey.sub(ec).mul(Fx64::from_ratio(44, 10))) } else { keep }
}

/// One ICME: arrival, sheath and obstacle durations (hours), |Bz|min (nT) and speed (km/s).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Icme {
    /// Arrival hour t_k.
    pub arrival: i64,
    /// |Bz|min, nT.
    pub bz: i64,
    /// Sheath duration, h.
    pub sheath: i64,
    /// Obstacle duration, h.
    pub obstacle: i64,
    /// Speed, km/s.
    pub speed: i64,
}

impl Icme {
    /// First hour of the obstacle.
    #[must_use]
    pub fn start(&self) -> Fx64 {
        Fx64::from_raw(self.arrival).add(Fx64::from_raw(self.sheath))
    }

    /// End of the obstacle.
    #[must_use]
    pub fn end(&self) -> Fx64 {
        self.start().add(Fx64::from_raw(self.obstacle))
    }

    /// Southward field at hour `t`: |Bz|min J0(2.405 |2 (t − t_c) / T_MO|) inside the obstacle, else 0
    /// (rows 21–23). The tabulated J0 is clamped at 0 (the table's last entry is −9 × 10⁻⁵).
    #[must_use]
    pub fn bs(&self, t: Fx64) -> Fx64 {
        let (s, e) = (self.start(), self.end());
        if t < s || t > e {
            return Fx64::ZERO;
        }
        let obstacle = Fx64::from_raw(self.obstacle);
        let centre = s.add(obstacle.div_int(2));
        let u = t.sub(centre).abs().mul_int(2).div(obstacle).min(Fx64::ONE);
        Fx64::from_raw(self.bz).mul(j0_profile(u))
    }
}

/// J0(2.405 u) for u in [0, 1] by linear interpolation in the frozen 1,025-entry table, at least 0.
#[must_use]
pub fn j0_profile(u: Fx64) -> Fx64 {
    let pos = u.mul_int(1_024);
    let i = usize::try_from(pos.floor_int()).unwrap_or(0).min(1_024);
    let lo = j0::J0_TABLE[i];
    let hi = j0::J0_TABLE[(i + 1).min(1_024)];
    let frac = pos.sub(Fx64::from_int(i32::try_from(i).unwrap_or(0)));
    let v = Fx64::from_raw(lo).add(Fx64::from_raw(hi - lo).mul(frac));
    v.max(Fx64::ZERO)
}

/// What one attempt produced, beyond the outcome (calibration, validation and the σ_V protocol).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunStats {
    /// S = −min Dst, Q32.32 raw.
    pub s: i64,
    /// Hour of the minimum.
    pub hour_of_min: u32,
    /// ICMEs inside the window.
    pub icmes: u32,
    /// Storms (disturbed periods whose minimum is ≤ −100 nT).
    pub storms: u32,
    /// Of those, severe or great (≤ −200 nT).
    pub severe: u32,
    /// Of those, great (≤ −350 nT).
    pub great: u32,
    /// Sum of the main-phase durations of the storms, hours.
    pub main_hours: u32,
    /// Sum of the recovery durations of the storms, hours (to the window end when not recovered).
    pub recovery_hours: u32,
}

/// The disturbed period (Dst < −10 nT) being followed.
#[derive(Clone, Copy)]
struct Period {
    /// Last hour with Dst ≥ −10 before the period.
    quiet: u32,
    /// Minimum Dst, Q32.32 raw.
    min: i64,
    /// Hour of that minimum.
    min_hour: u32,
}

/// Running trackers of one attempt.
#[derive(Clone)]
struct Tracker {
    dst: i64,
    min: i64,
    min_hour: u32,
    quiet: u32,
    open: Option<Period>,
    best: Option<(Period, u32)>,
    stats: RunStats,
}

impl Tracker {
    fn new() -> Tracker {
        Tracker { dst: 0, min: 0, min_hour: 0, quiet: 0, open: None, best: None, stats: RunStats::default() }
    }

    fn close(&mut self, end: u32) {
        let Some(p) = self.open.take() else { return };
        if p.min <= Fx64::from_int(INTENSE).raw() {
            self.stats.storms += 1;
            self.stats.severe += u32::from(p.min <= Fx64::from_int(SEVERE).raw());
            self.stats.great += u32::from(p.min <= Fx64::from_int(GREAT).raw());
            self.stats.main_hours += p.min_hour - p.quiet;
            self.stats.recovery_hours += end - p.min_hour;
        }
        if self.best.is_none_or(|(b, _)| p.min < b.min) {
            self.best = Some((p, end));
        }
    }

    /// Takes the state after hour `n` (the step from n to n + 1): `n1 = n + 1`.
    fn update(&mut self, dst: Fx64, n1: u32) {
        self.dst = dst.raw();
        if dst.raw() < self.min {
            self.min = dst.raw();
            self.min_hour = n1;
        }
        let recovered = dst >= Fx64::from_int(RECOVERED);
        if recovered {
            self.close(n1);
            self.quiet = n1;
        } else {
            match &mut self.open {
                Some(p) => {
                    if dst.raw() < p.min {
                        p.min = dst.raw();
                        p.min_hour = n1;
                    }
                }
                None => self.open = Some(Period { quiet: self.quiet, min: dst.raw(), min_hour: n1 }),
            }
        }
    }

    /// Storms so far, counting the open period when it already reached −100 nT.
    fn storms_so_far(&self) -> u8 {
        let open = self.open.is_some_and(|p| p.min <= Fx64::from_int(INTENSE).raw());
        u8::try_from(self.stats.storms + u32::from(open)).unwrap_or(u8::MAX)
    }
}

/// The draws of one attempt: ICME k, k = 0 … 63 (unmasked ones have `arrival` set; the others are
/// listed with `live[k] = false`).
#[derive(Clone)]
struct Draws {
    icmes: [Icme; SLOTS],
    live: [bool; SLOTS],
}

impl Draws {
    /// The ICMEs that arrive inside the window.
    fn live(&self) -> impl Iterator<Item = &Icme> {
        self.icmes.iter().zip(self.live.iter()).filter(|(_, l)| **l).map(|(c, _)| c)
    }
}

/// Draws up to `cap` ICMEs arriving after hour `from` (0 for a whole attempt) with the five
/// substreams of `seed`. The arrival process is memoryless, so a draw from hour `from` is a valid
/// future for any past.
fn draw(
    seed: &[u8; 32],
    perturb: Option<(u16, Fx64)>,
    sigma_v_raw: i64,
    rate: Fx64,
    from: usize,
    cap: usize,
) -> Result<Draws, SimError> {
    if cap == 0 || from >= HOURS {
        // No future left (the end of the window, or every slot already realised).
        return Ok(Draws { icmes: [Icme::default(); SLOTS], live: [false; SLOTS] });
    }
    let offset = Fx64::from_int(i32::try_from(from).unwrap_or(0));
    let horizon = Fx64::from_int(i32::try_from(HOURS - from).unwrap_or(0));
    let intensity = ConstantRate::new(rate, horizon).map_err(|_| SimError::Unsupported)?;
    let mut slots = ArrivalSlots::new(intensity, u32::try_from(cap).unwrap_or(0));
    let mut s = [
        Prng::substream(seed, 1),
        Prng::substream(seed, 2),
        Prng::substream(seed, 3),
        Prng::substream(seed, 4),
        Prng::substream(seed, 5),
    ];
    let pert = match perturb {
        Some((j, eps)) => {
            Some(Perturbation::new(seed, j, eps, PerturbationKind::Shift).map_err(|_| SimError::Unsupported)?)
        }
        None => None,
    };
    let sigma_v = Fx64::from_raw(sigma_v_raw);
    let mu_v = ln(Fx64::from_int(400));
    let (mu_bz, sg_bz) = (Fx64::from_ratio(2_030, 1_000), Fx64::from_ratio(649, 1_000));
    let (mu_sh, sg_sh) = (Fx64::from_ratio(2_013, 1_000), Fx64::from_ratio(606, 1_000));
    let (mu_mo, sg_mo) = (Fx64::from_ratio(3_082, 1_000), Fx64::from_ratio(538, 1_000));
    let mut d = Draws { icmes: [Icme::default(); SLOTS], live: [false; SLOTS] };
    let mut pairs = [(Fx64::ZERO, Fx64::ZERO); 4];
    for k in 0..cap {
        let slot = match &pert {
            None => slots.next_slot(&mut s[0]),
            Some(p) => slots.next_slot(&mut p.wrap(&mut s[0])),
        };
        if k % 2 == 0 {
            for (i, pair) in pairs.iter_mut().enumerate() {
                *pair = match &pert {
                    None => normal_pair(&mut s[i + 1]),
                    Some(p) => normal_pair(&mut p.wrap(&mut s[i + 1])),
                };
            }
        }
        let pick = |i: usize| if k % 2 == 0 { pairs[i].0 } else { pairs[i].1 };
        let Some(t) = slot.and_then(|sl| sl.time) else { continue };
        d.live[k] = true;
        d.icmes[k] = Icme {
            arrival: t.add(offset).raw(),
            bz: lognormal_mark(mu_bz, sg_bz, pick(0)).raw(),
            sheath: lognormal_mark(mu_sh, sg_sh, pick(1)).raw(),
            obstacle: lognormal_mark(mu_mo, sg_mo, pick(2)).raw(),
            speed: lognormal_mark(mu_v, sigma_v, pick(3)).raw(),
        };
    }
    Ok(d)
}

fn checkpoint(tr: &Tracker, n1: usize, active: u8, arrived: u8) -> Result<swanomaly_tsf::Checkpoint, SimError> {
    CheckpointWriter::new()
        .u16(u16::try_from(n1).unwrap_or(u16::MAX))
        .i64(tr.dst)
        .i64(tr.min)
        .u16(u16::try_from(tr.min_hour).unwrap_or(u16::MAX))
        .u8(active)
        .u8(arrived)
        .u8(tr.storms_so_far())
        .finish()
}

/// The **complete state** of an attempt at an hour boundary (AI plan, stage 1: a state that can be
/// cloned and resumed with fresh randomness by the rare-event algorithm). It holds the ring-current
/// index, every tracker, and every ICME already realised (arrival, marks); the ICMEs still to
/// come are not part of the state. It is private-platform code: not consensus, not the checkpoint
/// format of TDD §3 (23 bytes, a summary), and no TDD value changes.
///
/// - `advance_to` and `finish` are the attempt itself: `simulate` is `State::new` then `finish`, so
///   a run cut anywhere and continued from a clone is bit-identical to the uninterrupted run.
/// - `resume` clones the state and redraws only the future arrivals and marks from a fresh seed.
#[derive(Clone)]
pub struct State {
    hour: usize,
    tracker: Tracker,
    draws: Draws,
    sigma_v_raw: i64,
    core: Core,
    rate: Fx64,
}

impl State {
    /// The state at hour 0 of the attempt of `seed` (a robustness variant when `perturb` is given).
    pub fn new(seed: &[u8; 32], perturb: Option<(u16, Fx64)>, sigma_v_raw: i64) -> Result<State, SimError> {
        State::new_with_core(seed, perturb, sigma_v_raw, Core::default())
    }

    /// As [`State::new`] with another ring-current core (research: the SWX-01 revision protocol).
    pub fn new_with_core(
        seed: &[u8; 32],
        perturb: Option<(u16, Fx64)>,
        sigma_v_raw: i64,
        core: Core,
    ) -> Result<State, SimError> {
        State::new_with_rate(seed, perturb, sigma_v_raw, core, rate_per_hour())
    }

    /// As [`State::new_with_core`] with another ICME arrival rate per hour (research: the SWX-01 activity protocol).
    pub fn new_with_rate(
        seed: &[u8; 32],
        perturb: Option<(u16, Fx64)>,
        sigma_v_raw: i64,
        core: Core,
        rate: Fx64,
    ) -> Result<State, SimError> {
        Ok(State {
            hour: 0,
            tracker: Tracker::new(),
            draws: draw(seed, perturb, sigma_v_raw, rate, 0, SLOTS)?,
            sigma_v_raw,
            core,
            rate,
        })
    }

    /// Hours simulated so far.
    #[must_use]
    pub fn hour(&self) -> usize {
        self.hour
    }

    /// The ring-current index now, nT, Q32.32.
    #[must_use]
    pub fn dst(&self) -> Fx64 {
        Fx64::from_raw(self.tracker.dst)
    }

    /// The deepest index so far (S so far is its opposite), nT, Q32.32.
    #[must_use]
    pub fn running_min(&self) -> Fx64 {
        Fx64::from_raw(self.tracker.min)
    }

    /// A copy of this state whose future (the ICMEs not yet arrived) is drawn from `fresh`; the past
    /// and the ICMEs already arrived are unchanged. At hour 0 this is `State::new(fresh, …)`.
    pub fn resume(&self, fresh: &[u8; 32]) -> Result<State, SimError> {
        let now = Fx64::from_int(i32::try_from(self.hour).unwrap_or(0));
        let mut draws = Draws { icmes: [Icme::default(); SLOTS], live: [false; SLOTS] };
        let mut kept = 0usize;
        for c in self.draws.live().filter(|c| Fx64::from_raw(c.arrival) <= now) {
            draws.icmes[kept] = *c;
            draws.live[kept] = true;
            kept += 1;
        }
        let future = draw(fresh, None, self.sigma_v_raw, self.rate, self.hour, SLOTS - kept)?;
        for (k, (c, live)) in future.icmes.iter().zip(future.live.iter()).enumerate().take(SLOTS - kept) {
            draws.icmes[kept + k] = *c;
            draws.live[kept + k] = *live;
        }
        Ok(State {
            hour: self.hour,
            tracker: self.tracker.clone(),
            draws,
            sigma_v_raw: self.sigma_v_raw,
            core: self.core,
            rate: self.rate,
        })
    }

    /// Simulates up to hour `until` (at most 8,192), writing the checkpoints of TDD §3 into `out`
    /// when given.
    pub fn advance_to(&mut self, until: usize, mut out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<(), SimError> {
        for n in self.hour..until.min(HOURS) {
            let t = Fx64::from_int(i32::try_from(n).unwrap_or(0));
            // The largest active southward profile and the speed of the ICME that gives it.
            let mut bs = Fx64::ZERO;
            let mut speed = Fx64::ZERO;
            let mut active = 0u8;
            let mut arrived = 0u8;
            for c in self.draws.live() {
                arrived += u8::from(Fx64::from_raw(c.arrival) <= t);
                if t >= c.start() && t <= c.end() {
                    active += 1;
                    let b = c.bs(t);
                    if b > bs {
                        bs = b;
                        speed = Fx64::from_raw(c.speed);
                    }
                }
            }
            // Ey = V Bs, in mV/m for V in km/s and Bs in nT.
            let ey = speed.mul(bs).div_int(1_000);
            let next = dst_step_core(self.core, Fx64::from_raw(self.tracker.dst), ey);
            let n1 = n + 1;
            self.tracker.update(next, u32::try_from(n1).unwrap_or(u32::MAX));
            if n1 % CHECKPOINT_EVERY == 0
                && let Some(o) = out.as_deref_mut()
            {
                o.checkpoints[n1 / CHECKPOINT_EVERY - 1] = checkpoint(&self.tracker, n1, active, arrived)?;
            }
            self.hour = n1;
        }
        Ok(())
    }

    /// Runs to the end of the window and returns the statistics, filling `out` when given.
    pub fn finish(mut self, mut out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<RunStats, SimError> {
        self.advance_to(HOURS, out.as_deref_mut())?;
        let mut tr = self.tracker;
        tr.close(u32::try_from(HOURS).unwrap_or(u32::MAX));
        tr.stats.s = -tr.min;
        tr.stats.hour_of_min = tr.min_hour;
        tr.stats.icmes = u32::try_from(self.draws.live().count()).unwrap_or(u32::MAX);
        if let Some(o) = out {
            o.extreme_s = Fx64::from_raw(tr.stats.s);
            o.descriptor = descriptor(&tr, &self.draws);
        }
        Ok(tr.stats)
    }
}

/// Runs one attempt. `perturb` is a robustness variant (j, ε). Fills `out` when given.
pub fn simulate(
    seed: &[u8; 32],
    perturb: Option<(u16, Fx64)>,
    out: Option<&mut Outcome<CHECKPOINTS>>,
) -> Result<RunStats, SimError> {
    simulate_with_sigma(seed, perturb, out, SIGMA_V_RAW)
}

/// As [`simulate`] with another speed log-width (research: the σ_V protocol of README.md).
pub fn simulate_with_sigma(
    seed: &[u8; 32],
    perturb: Option<(u16, Fx64)>,
    out: Option<&mut Outcome<CHECKPOINTS>>,
    sigma_v_raw: i64,
) -> Result<RunStats, SimError> {
    State::new(seed, perturb, sigma_v_raw)?.finish(out)
}

/// As [`simulate_with_core`] with another arrival rate, ICMEs per year in hundredths (research: the SWX-01 activity protocol; 1640 is the signed 16.4).
pub fn simulate_with_rate(
    seed: &[u8; 32],
    sigma_v_raw: i64,
    core: Core,
    icmes_per_year_x100: i64,
) -> Result<RunStats, SimError> {
    let rate = Fx64::from_ratio(icmes_per_year_x100, 8_766 * 100);
    State::new_with_rate(seed, None, sigma_v_raw, core, rate)?.finish(None)
}

/// As [`simulate_with_sigma`] with another ring-current core (research: the SWX-01 revision protocol).
pub fn simulate_with_core(
    seed: &[u8; 32],
    perturb: Option<(u16, Fx64)>,
    out: Option<&mut Outcome<CHECKPOINTS>>,
    sigma_v_raw: i64,
    core: Core,
) -> Result<RunStats, SimError> {
    State::new_with_core(seed, perturb, sigma_v_raw, core)?.finish(out)
}

fn clamp_unit(v: Fx64) -> Fx32 {
    v.clamp(Fx64::ZERO, Fx64::ONE).to_fx32()
}

/// The six dimensions of TDD §6.
fn descriptor(tr: &Tracker, d: &Draws) -> [Fx32; DESCRIPTOR_MAX] {
    use calibration::{MU_S, S_S};
    let mut out = [Fx32::ZERO; DESCRIPTOR_MAX];
    out[0] = swanomaly_engines::magnitude(Fx64::from_raw(tr.stats.s), MU_S, S_S);
    let Some((period, end)) = tr.best else { return out };
    let (quiet, min_hour) = (period.quiet, period.min_hour);
    // 2 Main phase: hours from the last quiet hour to the minimum, / 64.
    out[1] = clamp_unit(Fx64::from_int(i32::try_from(min_hour - quiet).unwrap_or(0)).div_int(64));
    // 3 Recovery: hours from the minimum to the end of the disturbed period (window end when not
    // recovered), / 256.
    out[2] = clamp_unit(Fx64::from_int(i32::try_from(end - min_hour).unwrap_or(0)).div_int(256));
    // 4 Onset: hour of the main-phase start, / 8,192.
    out[3] = clamp_unit(Fx64::from_ratio(i64::from(quiet), 8_192));
    // 5 Successive ICMEs: obstacles overlapping the main phase, / 4.
    let (a, b) =
        (Fx64::from_int(i32::try_from(quiet).unwrap_or(0)), Fx64::from_int(i32::try_from(min_hour).unwrap_or(0)));
    let overlapping = d.live().filter(|c| c.start() <= b && c.end() >= a).count();
    out[4] = clamp_unit(Fx64::from_int(i32::try_from(overlapping).unwrap_or(0)).div_int(4));
    // 6 Storm count: storms with Dst ≤ −100 nT, / 32.
    out[5] = clamp_unit(Fx64::from_int(i32::try_from(tr.stats.storms).unwrap_or(0)).div_int(32));
    out
}

/// The SWX-01 v2 reference simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Swx01;

impl Simulator<CHECKPOINTS> for Swx01 {
    const TABLE_ID: u32 = 9_001;
    const VERSION: u32 = 2;
    const DESCRIPTOR_LEN: usize = DESCRIPTOR_LEN;
    /// TDD §7.1: noise-driven (random arrivals and marks on a stable linear relaxation).
    const DYNAMICS: Dynamics = Dynamics::NoiseDriven;

    fn run(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        Self::run_traced(seed, out, &mut NoTrace)
    }

    fn run_traced(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>, _sink: &mut dyn TraceSink) -> Result<(), SimError> {
        simulate(seed, None, Some(out)).map(|_| ())
    }

    fn run_perturbed(seed: &[u8; 32], k: u16, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        run_perturbed_with(seed, k, EPS_ROBUST, out)
    }
}

/// Robustness variant `k` (1 to 8) with shift size `eps` (research: the ε measurement of README.md).
pub fn run_perturbed_with(seed: &[u8; 32], k: u16, eps: Fx64, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
    if !(1..=8).contains(&k) {
        return Err(SimError::Unsupported);
    }
    simulate(seed, Some((k, eps)), Some(out)).map(|_| ())
}

/// Calibration statistics of one attempt (S, then the storm counts for validation).
pub fn run_stats(seed: &[u8; 32]) -> Result<[i64; 1], SimError> {
    Ok([simulate(seed, None, None)?.s])
}

/// The full statistics of one attempt (validation and the σ_V protocol, private platform).
pub fn run_summary(seed: &[u8; 32]) -> Result<RunStats, SimError> {
    simulate(seed, None, None)
}

#[cfg(test)]
mod tests;
