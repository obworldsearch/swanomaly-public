//! # ATM-04 v1 — Tropical cyclone intensity (reference simulator)
//!
//! Implements an internal working paper, signed by
//! delegation (ADR 0055). Devnet only until the whole §12 check list passes and the founder signs.
//!
//! - Model (TDD §2.2): the fast intensity simulator of Emanuel (2017), two ODEs for the maximum
//!   wind `V` and the inner-core moisture `m`, in a synthetic environment (shear from random-phase
//!   Fourier series, Emanuel et al. 2006), per-attempt potential intensity, mixed-layer depth and
//!   translation speed drawn in the published ranges (TDD rows 21, 21a, 22a).
//! - Discretisation (TDD §3): leap-frog with an Asselin filter of 0.1, Δt = 240 s, 5,376 steps, a
//!   first Euler step; the synthetic winds are evaluated every 8 steps and held in between; 64
//!   checkpoints of 32 bytes, one every 84 steps.
//! - Randomness (TDD §4): substream 0 the environment (V_p, h_m, u_T, then two words reserved for
//!   the TDD's other draws and unused); substream 1 the 4 × 15 phases of the wind series;
//!   substream 16 + j the robustness variant j (every phase shifted by ε v, v uniform in [−1, 1)).
//! - S (TDD §5): the largest V of the run, Q32.32; ties: earliest step.
//!
//! Open rows adopted as proposals (README, FQ-258): RH₆₀₀ not drawn (m₀ = 1, the cap of
//! m₀ = 1.2 RH₆₀₀), V_p constant per attempt, no translation added to S, run of 5,376 steps.
//! Fixed point and integers only (§9.4).

#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDD's mathematical notation")]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

pub mod calibration;
mod frozen;

use swanomaly_engines::trace::CheckpointWriter;
use swanomaly_engines::uniform::{UniformSource, unit_closed_open};
use swanomaly_fixmath::trans::{exp, ln, sin_cos, sqrt, tanh};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::params::DESCRIPTOR_MAX;
use swanomaly_prng::Prng;
use swanomaly_tsf::{Dynamics, NoTrace, Outcome, SimError, Simulator, TraceSink};

/// The 1,000 golden vectors of this version (§9.8).
pub const GOLDEN_V1: &str = include_str!("../golden/v1.json");

/// Time steps per attempt (row 26, adopted default: 14.9 days).
pub const STEPS: usize = 5_376;
/// Checkpoints per attempt (§3, row 29).
pub const CHECKPOINTS: usize = 64;
/// Steps between checkpoints.
const CHECKPOINT_EVERY: usize = STEPS / CHECKPOINTS;
/// Checkpoint size in bytes (§3).
pub const CHECKPOINT_BYTES: usize = 32;
/// Descriptor dimensions (§6).
pub const DESCRIPTOR_LEN: usize = 8;
/// Steps between evaluations of the synthetic winds (30 minutes).
const WIND_EVERY: usize = 8;
/// Fourier components of each wind series (row 17).
const COMPONENTS: usize = 15;
/// Steps in 24 hours (descriptor 4).
const DAY: usize = 360;

/// Robustness phase shift ε (decision 2, row 27: a design choice). Set by the shared procedure of 2026-12-02
/// (an internal working paper): from the shared default 10⁻³ (4,294,967 / 2^32, 128 of 128 persist) doubled six
/// times; 112 of 128 events (88 %) persist.
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(274_877_888);

/// The synthetic shear: the amplitudes of the two components, m s⁻¹ (row 19, CALIBRATED on the
/// interquartile range 4.5–11.0 m s⁻¹ of Rios-Berrios & Torn 2017; the fit is `shear_fit` in the
/// tests and its result is in README.md).
pub const SHEAR_AMP_U_RAW: i64 = frozen::SHEAR_AMP_U_RAW;
/// See [`SHEAR_AMP_U_RAW`].
pub const SHEAR_AMP_V_RAW: i64 = frozen::SHEAR_AMP_V_RAW;

/// Latitude in Willoughby's R_max (TDD Eq. 7a names φ but gives no value or range): PROVISIONAL
/// 20°, it only shifts descriptor 3 by a constant factor (README, FQ-258).
const LATITUDE_DEG: i32 = 20;

/// Genesis is rejected above this shear (row 18), m s⁻¹.
const GENESIS_SHEAR_MAX: i32 = 12;

/// ½ (C_D/h) Δt with C_D = 1.2 × 10⁻³, h = 1,400 m, Δt = 240 s (rows 9, 11).
fn kd() -> Fx64 {
    Fx64::from_ratio(144, 1_400_000)
}

/// Γ^(−0.4) with Γ = 8 K per 100 m (rows 7, 21b).
fn gamma_factor() -> Fx64 {
    exp(ln(Fx64::from_int(8)).mul(Fx64::from_ratio(-4, 10)))
}

/// The per-attempt environment: potential intensity, mixed-layer depth, translation speed, and the
/// 4 × 15 phases of the wind series (u850, v850, u250, v250).
#[derive(Clone)]
struct Env {
    vp: Fx64,
    hm: Fx64,
    ut: Fx64,
    phase: [[Fx64; COMPONENTS]; 4],
}

/// `F(t)` of Emanuel et al. (2006, Eqs. S1–S3) at the `j`-th wind update (t = j/45 days,
/// T = 15 days): `√(2/Σ n⁻³) Σ n^(−3/2) sin(2π (n t/T + X_n))`, unit variance.
fn series(phase: &[Fx64; COMPONENTS], j: usize) -> Fx64 {
    let mut sum_inv3 = Fx64::ZERO;
    for n in 1..=COMPONENTS {
        let n = Fx64::from_int(i32::try_from(n).unwrap_or(1));
        sum_inv3 = sum_inv3.add(Fx64::ONE.div(n.mul(n).mul(n)));
    }
    let norm = sqrt(Fx64::from_int(2).div(sum_inv3));
    let mut acc = Fx64::ZERO;
    for (k, x) in phase.iter().enumerate() {
        let n = k + 1;
        // n t / T = n j / (45 · 15) = n j / 675: reduce modulo 1 in integers first.
        let frac = Fx64::from_ratio(i64::try_from(n * j % 675).unwrap_or(0), 675);
        let mut arg = frac.add(*x);
        if arg >= Fx64::ONE {
            arg = arg.sub(Fx64::ONE);
        }
        let (s, _) = sin_cos(Fx64::TWO_PI.mul(arg));
        let nf = Fx64::from_int(i32::try_from(n).unwrap_or(1));
        acc = acc.add(s.div(nf.mul(sqrt(nf))));
    }
    acc.mul(norm)
}

/// The shear vector at the `j`-th wind update: `(a_u (F_u250 − F_u850), a_v (F_v250 − F_v850))`.
#[must_use]
pub fn shear_components(phase: &[[Fx64; COMPONENTS]; 4], j: usize, amp_u: Fx64, amp_v: Fx64) -> (Fx64, Fx64) {
    let su = amp_u.mul(series(&phase[2], j).sub(series(&phase[0], j)));
    let sv = amp_v.mul(series(&phase[3], j).sub(series(&phase[1], j)));
    (su, sv)
}

/// What one attempt produced, beyond the outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunStats {
    /// S = the largest V, Q32.32 raw (0 when genesis is rejected).
    pub s: i64,
    /// Step of the peak.
    pub peak_step: u32,
    /// The attempt was rejected at genesis (shear above 12 m s⁻¹).
    pub rejected: bool,
    /// V_p, Q32.32 raw.
    pub vp: i64,
    /// Largest 24 h increase of V, Q32.32 raw.
    pub max_rate: i64,
    /// α at the peak, Q32.32 raw.
    pub alpha_at_peak: i64,
    /// Shear magnitude at the peak, Q32.32 raw.
    pub shear_at_peak: i64,
}

/// The **complete state** of an attempt after `step` of the 5,376 steps (AI plan, stage 1: a state
/// that can be cloned and resumed with fresh randomness by the rare-event algorithm): the leap-frog
/// pair of `(V, m)`, the held shear, the environment with the wind phases, the 24-hour history
/// and every running statistic. Private-platform code, not consensus; no TDD value changes.
///
/// - `advance_to` and `finish` are the attempt itself: `simulate` is `State::new` then `finish`, so a
///   run cut anywhere and continued from a clone is bit-identical to the uninterrupted run.
/// - The environment is a smooth function of its phases, so `resume` gives a clone fresh
///   randomness the way the robustness variants do (decision 2): every phase is shifted by `ε v`,
///   `v` uniform in [−1, 1) from the fresh seed; it changes the shear from the next wind update on
///   and leaves the past untouched. A zero shift returns an identical copy.
#[derive(Clone)]
pub struct State {
    env: Env,
    step: usize,
    rejected: bool,
    v: Fx64,
    m: Fx64,
    v_prev: Fx64,
    m_prev: Fx64,
    shear: (Fx64, Fx64),
    v_hist: [i32; STEPS + 1],
    s: Fx64,
    peak_step: usize,
    alpha_peak: Fx64,
    shear_peak: Fx64,
    max_rate: Fx64,
    alpha_now: Fx64,
}

fn mag(s: (Fx64, Fx64)) -> Fx64 {
    sqrt(s.0.mul(s.0).add(s.1.mul(s.1)))
}

impl State {
    /// The state at step 0 of the attempt of `seed` (a robustness variant when `variant` is given).
    #[must_use]
    pub fn new(seed: &[u8; 32], variant: Option<(u16, Fx64)>) -> State {
        let mut e = Prng::substream(seed, 0);
        let mut draw =
            |lo: i32, span: i32| Fx64::from_int(lo).add(unit_closed_open(e.next_word()).mul_int(i64::from(span)));
        // V_p in 40–100 m/s, h_m in 20–80 m, u_T in 4–10 m/s (rows 21, 21a, 22a).
        let (vp, hm, ut) = (draw(40, 60), draw(20, 60), draw(4, 6));
        let mut ph = Prng::substream(seed, 1);
        let mut shifter = variant.map(|(j, _)| Prng::substream(seed, 16 + u64::from(j)));
        let mut phase = [[Fx64::ZERO; COMPONENTS]; 4];
        for series_phases in &mut phase {
            for x in series_phases.iter_mut() {
                let mut v = unit_closed_open(ph.next_word());
                if let (Some(p), Some((_, eps))) = (shifter.as_mut(), variant) {
                    let w = unit_closed_open(p.next_word()).mul_int(2).sub(Fx64::ONE);
                    v = wrap01(v.add(eps.mul(w)));
                }
                *x = v;
            }
        }
        let env = Env { vp, hm, ut, phase };
        let shear = shear_components(&env.phase, 0, Fx64::from_raw(SHEAR_AMP_U_RAW), Fx64::from_raw(SHEAR_AMP_V_RAW));
        let rejected = mag(shear) > Fx64::from_int(GENESIS_SHEAR_MAX);
        let v0 = if rejected { Fx64::ZERO } else { Fx64::from_int(12) };
        #[allow(
            clippy::large_stack_arrays,
            reason = "21 KiB history of V for the 24-hour increase, no allocator in the hot path"
        )]
        let mut v_hist = [0i32; STEPS + 1];
        v_hist[0] = v0.to_fx32().raw();
        State {
            env,
            step: 0,
            rejected,
            v: v0,
            // m₀ = 1.2 RH₆₀₀ capped at 1: RH₆₀₀ is OPEN (row 21c), the proposal starts at the cap.
            m: if rejected { Fx64::ZERO } else { Fx64::ONE },
            v_prev: v0,
            m_prev: if rejected { Fx64::ZERO } else { Fx64::ONE },
            shear,
            v_hist,
            s: v0,
            peak_step: 0,
            alpha_peak: Fx64::ZERO,
            shear_peak: mag(shear),
            max_rate: Fx64::ZERO,
            alpha_now: Fx64::ZERO,
        }
    }

    /// Steps simulated so far (of 5,376).
    #[must_use]
    pub fn step(&self) -> usize {
        self.step
    }

    /// The maximum wind now, m s⁻¹.
    #[must_use]
    pub fn v(&self) -> Fx64 {
        self.v
    }

    /// The inner-core moisture now, in [0, 1].
    #[must_use]
    pub fn m(&self) -> Fx64 {
        self.m
    }

    /// The largest V so far, m s⁻¹ (S so far).
    #[must_use]
    pub fn running_s(&self) -> Fx64 {
        self.s
    }

    /// The shear magnitude held now, m s⁻¹.
    #[must_use]
    pub fn shear(&self) -> Fx64 {
        mag(self.shear)
    }

    /// The potential intensity of this attempt, m s⁻¹.
    #[must_use]
    pub fn potential_intensity(&self) -> Fx64 {
        self.env.vp
    }

    /// The attempt was rejected at genesis.
    #[must_use]
    pub fn rejected(&self) -> bool {
        self.rejected
    }

    /// A copy whose future wind phases are shifted by `shift · v` from `fresh` (zero shift: identical).
    #[must_use]
    pub fn resume(&self, fresh: &[u8; 32], shift: Fx64) -> State {
        let mut next = self.clone();
        let mut words = Prng::substream(fresh, 1);
        for series_phases in &mut next.env.phase {
            for x in series_phases.iter_mut() {
                let w = unit_closed_open(words.next_word()).mul_int(2).sub(Fx64::ONE);
                if shift.raw() != 0 {
                    *x = wrap01(x.add(shift.mul(w)));
                }
            }
        }
        next
    }

    /// α = 1 − 0.87 e^(−z) with z = 0.01 Γ^(−0.4) h_m u_T V_p / V (V ≥ 1 m/s guard, z ≤ 32).
    fn alpha(&self, v: Fx64) -> Fx64 {
        let z = Fx64::from_ratio(1, 100)
            .mul(gamma_factor())
            .mul(self.env.hm)
            .mul(self.env.ut)
            .mul(self.env.vp)
            .div(v.max(Fx64::ONE))
            .min(Fx64::from_int(32));
        Fx64::ONE.sub(Fx64::from_ratio(87, 100).mul(exp(z.neg())))
    }

    /// `(g_V, g_m)`: the brackets of Eqs. 2–3, with `dV/dt = ½ (C_D/h) g_V`.
    fn tendencies(&self, v: Fx64, m: Fx64) -> (Fx64, Fx64) {
        let a = self.alpha(v);
        let (eps, kappa) = (Fx64::from_ratio(33, 100), Fx64::from_ratio(1, 10));
        let beta = Fx64::ONE.sub(eps).sub(kappa);
        let gamma = eps.add(a.mul(kappa));
        let m3 = m.mul(m).mul(m);
        let vp2 = self.env.vp.mul(self.env.vp);
        let gv = a.mul(beta).mul(vp2).mul(m3).sub(Fx64::ONE.sub(gamma.mul(m3)).mul(v.mul(v)));
        let s = mag(self.shear);
        let gm = Fx64::ONE.sub(m).mul(v).sub(Fx64::from_ratio(22, 10).mul(s).mul(m));
        (gv, gm)
    }

    /// Simulates up to step `until` (at most 5,376), writing the checkpoints of TDD §3 into `out`
    /// when given.
    pub fn advance_to(&mut self, until: usize, mut out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<(), SimError> {
        let (amp_u, amp_v) = (Fx64::from_raw(SHEAR_AMP_U_RAW), Fx64::from_raw(SHEAR_AMP_V_RAW));
        let nu = Fx64::from_ratio(1, 10);
        for n in self.step..until.min(STEPS) {
            if n % WIND_EVERY == 0 {
                self.shear = shear_components(&self.env.phase, n / WIND_EVERY, amp_u, amp_v);
            }
            if !self.rejected {
                let (gv, gm) = self.tendencies(self.v, self.m);
                let (v_next, m_next) = if n == 0 {
                    // First step: Euler forward.
                    (self.v.add(kd().mul(gv)), self.m.add(kd().mul(gm)))
                } else {
                    (self.v_prev.add(kd().mul(gv).mul_int(2)), self.m_prev.add(kd().mul(gm).mul_int(2)))
                };
                let v_next = v_next.max(Fx64::ZERO);
                let m_next = m_next.clamp(Fx64::ZERO, Fx64::ONE);
                // Asselin filter of the middle level.
                let v_filtered = self.v.add(nu.mul(self.v_prev.sub(self.v.mul_int(2)).add(v_next)));
                let m_filtered = self.m.add(nu.mul(self.m_prev.sub(self.m.mul_int(2)).add(m_next)));
                self.v_prev = v_filtered;
                self.m_prev = m_filtered.clamp(Fx64::ZERO, Fx64::ONE);
                self.v = v_next;
                self.m = m_next;
            }
            let done = n + 1;
            self.alpha_now = self.alpha(self.v);
            self.v_hist[done] = self.v.to_fx32().raw();
            if done >= DAY {
                let rate = Fx32::from_raw(self.v_hist[done] - self.v_hist[done - DAY]).to_fx64();
                self.max_rate = self.max_rate.max(rate);
            }
            if self.v > self.s {
                self.s = self.v;
                self.peak_step = done;
                self.alpha_peak = self.alpha_now;
                self.shear_peak = mag(self.shear);
            }
            if done % CHECKPOINT_EVERY == 0
                && let Some(o) = out.as_deref_mut()
            {
                o.checkpoints[done / CHECKPOINT_EVERY - 1] = CheckpointWriter::new()
                    .u32(u32::try_from(done).unwrap_or(u32::MAX))
                    .i64(self.s.raw())
                    .fx32(self.v.to_fx32())
                    .fx32(self.m.to_fx32())
                    .fx32(self.env.vp.to_fx32())
                    .fx32(mag(self.shear).to_fx32())
                    .fx32(self.alpha_now.to_fx32())
                    .finish()?;
            }
            self.step = done;
        }
        Ok(())
    }

    /// Runs to the end of the attempt and returns the statistics, filling `out` when given.
    pub fn finish(mut self, mut out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<RunStats, SimError> {
        self.advance_to(STEPS, out.as_deref_mut())?;
        let stats = RunStats {
            s: if self.rejected { 0 } else { self.s.raw() },
            peak_step: u32::try_from(self.peak_step).unwrap_or(u32::MAX),
            rejected: self.rejected,
            vp: self.env.vp.raw(),
            max_rate: self.max_rate.raw(),
            alpha_at_peak: self.alpha_peak.raw(),
            shear_at_peak: self.shear_peak.raw(),
        };
        if let Some(o) = out {
            o.extreme_s = Fx64::from_raw(stats.s);
            o.descriptor = descriptor(&stats);
        }
        Ok(stats)
    }
}

fn wrap01(x: Fx64) -> Fx64 {
    let mut v = x;
    while v >= Fx64::ONE {
        v = v.sub(Fx64::ONE);
    }
    while v < Fx64::ZERO {
        v = v.add(Fx64::ONE);
    }
    v
}

/// Descriptor normalisations of dimensions 2 and 4 (μ, s), measured over the 2^16 golden seeds by the
/// test `descriptor_constants` (README.md) and frozen here; not part of the generated calibration.
mod norm {
    use swanomaly_fixmath::Fx64;
    /// Mean and standard deviation of `½ S²` (descriptor 2, the eyewall pressure deficit proxy).
    pub const MU_Q: Fx64 = Fx64::from_raw(super::frozen::MU_Q_RAW);
    pub const S_Q: Fx64 = Fx64::from_raw(super::frozen::S_Q_RAW);
    /// Mean and standard deviation of the largest 24 h increase of V (descriptor 4).
    pub const MU_R: Fx64 = Fx64::from_raw(super::frozen::MU_R_RAW);
    pub const S_R: Fx64 = Fx64::from_raw(super::frozen::S_R_RAW);
}

/// The eight dimensions of TDD §6.
fn descriptor(stats: &RunStats) -> [Fx32; DESCRIPTOR_MAX] {
    use calibration::{MU_S, S_S};
    let mut d = [Fx32::ZERO; DESCRIPTOR_MAX];
    if stats.rejected {
        return d;
    }
    let s = Fx64::from_raw(stats.s);
    d[0] = swanomaly_engines::magnitude(s, MU_S, S_S);
    // 2 Minimum pressure: Eq. 16 gives ln(p0/p_eyewall) = ½ V² / (R_d T_s); R_d T_s is a constant
    // that the calibrated normalisation cancels, so the dimension is built on ½ V² (README).
    d[1] = swanomaly_engines::magnitude(s.mul(s).div_int(2), norm::MU_Q, norm::S_Q);
    // 3 Radius of maximum wind: 46.4 exp(−0.0155 V + 0.0169 φ) km / 100, in [0, 1].
    let r = Fx64::from_ratio(464, 10)
        .mul(exp(Fx64::from_ratio(-155, 10_000)
            .mul(s)
            .add(Fx64::from_ratio(169, 10_000).mul_int(i64::from(LATITUDE_DEG)))))
        .div_int(100);
    d[2] = r.clamp(Fx64::ZERO, Fx64::ONE).to_fx32();
    // 4 Intensification rate.
    d[3] = swanomaly_engines::magnitude(Fx64::from_raw(stats.max_rate), norm::MU_R, norm::S_R);
    // 5 Time to peak.
    d[4] = Fx64::from_ratio(i64::from(stats.peak_step), 5_376).clamp(Fx64::ZERO, Fx64::ONE).to_fx32();
    // 6 Ocean feedback α at the peak.
    d[5] = Fx64::from_raw(stats.alpha_at_peak).clamp(Fx64::ZERO, Fx64::ONE).to_fx32();
    // 7 Shear at the peak: tanh(S_shear / 20).
    d[6] = tanh(Fx64::from_raw(stats.shear_at_peak).div_int(20)).to_fx32();
    // 8 Potential-intensity ratio: S / V_p clamped to [0, 1.5], divided by 1.5.
    let ratio = s.div(Fx64::from_raw(stats.vp).max(Fx64::ONE)).clamp(Fx64::ZERO, Fx64::from_ratio(3, 2));
    d[7] = ratio.div(Fx64::from_ratio(3, 2)).to_fx32();
    d
}

/// Runs one attempt. `variant` is a robustness variant `(j, ε)`. Fills `out` when given.
pub fn simulate(
    seed: &[u8; 32],
    variant: Option<(u16, Fx64)>,
    out: Option<&mut Outcome<CHECKPOINTS>>,
) -> Result<RunStats, SimError> {
    State::new(seed, variant).finish(out)
}

/// The ATM-04 v1 reference simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Atm04;

impl Simulator<CHECKPOINTS> for Atm04 {
    const TABLE_ID: u32 = 1_004;
    const VERSION: u32 = 1;
    const DESCRIPTOR_LEN: usize = DESCRIPTOR_LEN;
    /// TDD §7: a forcing perturbation (the wind phases); the model is not chaotic.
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

/// Robustness variant `k` (1 to 8) with phase shift `eps` (research: the ε measurement of README.md).
pub fn run_perturbed_with(seed: &[u8; 32], k: u16, eps: Fx64, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
    if !(1..=8).contains(&k) {
        return Err(SimError::Unsupported);
    }
    simulate(seed, Some((k, eps)), Some(out)).map(|_| ())
}

/// Calibration statistics of one attempt: S.
pub fn run_stats(seed: &[u8; 32]) -> Result<[i64; 1], SimError> {
    Ok([simulate(seed, None, None)?.s])
}

/// The full statistics of one attempt (validation, private platform).
pub fn run_summary(seed: &[u8; 32]) -> Result<RunStats, SimError> {
    simulate(seed, None, None)
}

#[cfg(test)]
mod tests;
