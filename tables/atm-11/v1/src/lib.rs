//! # ATM-11 v1 — Lorenz-96 extremes (reference simulator)
//!
//! Implements the Table Design Document of Appendix C
//! of the specification. Every value of that TDD is a proposal until a human domain reviewer
//! signs it (§0, §9.10); until then this table may run on devnet only (see `manifest.toml`).
//!
//! - Model (C.2): K = 40 sites on a ring, dX_k = [(X_{k+1} − X_{k−2}) X_{k−1} − X_k + F] dt + σ dW_k,
//!   F = 8, σ = 0.30; X_k(0) = F + 0.01 v_k, v_k uniform in [−1, 1) from substream 0.
//! - Discretisation (C.3): dt = 0.05, classic RK4 then σ√dt ξ_k, N = 2,048 steps, 256 spin-up,
//!   a 92-byte checkpoint every 32 steps.
//! - Randomness (C.4): substream 1 gives ξ by Box–Muller pairs, sites 0 to 39 in order;
//!   substream 16 + j gives the signs of robustness variant j.
//! - S (C.5): the largest 16-step windowed local energy ½X² over sites and steps 271..2047.
//! - Fixed point (C.8): Q32.32 state, frozen constants, |X| asserted below 64 in debug builds and
//!   saturated at 64 in release builds.
//!
//! Points the TDD leaves open are fixed here and listed in `README.md` for the domain reviewer.

#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDD's mathematical notation (X_k, Cal_t(b), μ_S)")]
#![deny(clippy::float_arithmetic)]
#![allow(clippy::indexing_slicing)]

pub mod calibration;
pub mod research;

/// The 1,000 golden vectors of this version (§9.8): JSON with `seed` and `trace_digest` in hex.
/// Every engine must reproduce all of them before it mines.
pub const GOLDEN_V1: &str = include_str!("../golden/v1.json");

use swanomaly_fixmath::trans::{cos, sin, tanh};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_prng::Prng;
use swanomaly_tsf::{Checkpoint, Dynamics, NoTrace, Outcome, SimError, Simulator, StepBudget, TraceSink};

/// Sites.
pub const K: usize = 40;
/// Steps per attempt.
pub const N: usize = 2_048;
/// Spin-up steps excluded from S and descriptors.
pub const SPIN_UP: usize = 256;
/// Window of the local energy, in steps.
pub const WINDOW: usize = 16;
/// First step entering S: 256 + 16 − 1.
pub const FIRST_OBSERVED: usize = SPIN_UP + WINDOW - 1;

/// Compile-time constants as i64 for fixed-point divisions (all far below 2^31).
#[allow(clippy::cast_possible_wrap, reason = "small compile-time constants")]
const K_I64: i64 = K as i64;
#[allow(clippy::cast_possible_wrap, reason = "small compile-time constants")]
const TIMING_SPAN: i64 = (N - 1 - FIRST_OBSERVED) as i64;
/// Steps between checkpoints.
pub const CHECKPOINT_EVERY: usize = 32;
/// Checkpoints per attempt.
pub const CHECKPOINTS: usize = N / CHECKPOINT_EVERY;
/// Checkpoint size: step `u32`, 40 × Q8.8 `i16`, running maximum `i64`.
pub const CHECKPOINT_BYTES: usize = 4 + 2 * K + 8;

/// F = 8.
pub const F: Fx64 = Fx64::from_raw(34_359_738_368);
/// dt = 0.05.
pub const DT: Fx64 = Fx64::from_raw(214_748_365);
/// dt / 2.
pub const HALF_DT: Fx64 = Fx64::from_raw(107_374_182);
/// dt / 6.
pub const DT_SIXTH: Fx64 = Fx64::from_raw(35_791_394);
/// σ √dt = 0.30 × √0.05.
pub const SIGMA_SQRT_DT: Fx64 = Fx64::from_raw(288_115_165);
/// Initial-condition amplitude 0.01.
pub const EPS_IC: Fx64 = Fx64::from_raw(42_949_673);
/// Robustness perturbation 8 × 10⁻⁶.
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(34_360);
/// Robustness lead L (TDD §7, row 40, signed 2026-11-23): round(τ_d · log₂(σ_X / ε) / dt) =
/// round(0.42 × log₂(3.6 / 8 × 10⁻⁶) / 0.05) = 158 steps, from the error-doubling time and the
/// climatological standard deviation of Lorenz & Emanuel (1998, p. 403).
pub const ROBUST_LEAD: usize = 158;
/// Hard bound on |X|.
pub const X_BOUND: Fx64 = Fx64::from_int(64);

const TOTALS_RING: usize = 128;
const ARGMAX_RING: usize = 64;
#[allow(clippy::cast_possible_wrap, reason = "small compile-time constants")]
const DRIFT_SPAN: i64 = (ARGMAX_RING * K / 2) as i64;

type State = [Fx64; K];

fn tendency(x: &State) -> State {
    core::array::from_fn(|k| {
        let (kp1, km1, km2) = (x[(k + 1) % K], x[(k + K - 1) % K], x[(k + K - 2) % K]);
        kp1.sub(km2).mul(km1).sub(x[k]).add(F)
    })
}

fn axpy(x: &State, a: Fx64, d: &State) -> State {
    core::array::from_fn(|k| x[k].add(a.mul(d[k])))
}

/// One RK4 step in the exact order of C.8.
fn rk4_step(x: &mut State) {
    let k1 = tendency(x);
    let k2 = tendency(&axpy(x, HALF_DT, &k1));
    let k3 = tendency(&axpy(x, HALF_DT, &k2));
    let k4 = tendency(&axpy(x, DT, &k3));
    for k in 0..K {
        let sum = k1[k].add(k2[k].mul_int(2)).add(k3[k].mul_int(2)).add(k4[k]);
        x[k] = x[k].add(DT_SIXTH.mul(sum));
    }
}

/// Stochastic forcing: 20 Box–Muller pairs, sites 0 to 39 in order (C.4).
fn add_noise(x: &mut State, noise: &mut Prng) {
    for j in 0..K / 2 {
        let (a, b) = noise.standard_normal_pair();
        x[2 * j] = x[2 * j].add(SIGMA_SQRT_DT.mul(a));
        x[2 * j + 1] = x[2 * j + 1].add(SIGMA_SQRT_DT.mul(b));
    }
}

fn bound(x: &mut State) {
    for v in x.iter_mut() {
        debug_assert!(v.abs() < X_BOUND, "|X| reached the hard bound of C.8");
        *v = Fx64::clamp(*v, X_BOUND.neg(), X_BOUND);
    }
}

/// ½ X² in Q32.32, floored.
fn local_energy(x: Fx64) -> i64 {
    x.mul(x).raw() >> 1
}

/// Sliding 16-step windows of local energy per site.
#[derive(Clone)]
struct Windows {
    ring: [[i64; WINDOW]; K],
    sums: [i64; K],
    pos: usize,
}

impl Windows {
    fn new() -> Windows {
        Windows { ring: [[0; WINDOW]; K], sums: [0; K], pos: 0 }
    }

    /// Pushes step n and returns the total energy Σ e_k(n).
    fn push(&mut self, x: &State) -> i64 {
        let mut total = 0i64;
        for k in 0..K {
            let e = local_energy(x[k]);
            self.sums[k] += e - self.ring[k][self.pos];
            self.ring[k][self.pos] = e;
            total += e;
        }
        self.pos = (self.pos + 1) % WINDOW;
        total
    }

    /// ē_k: mean over the window, floored.
    fn mean(&self, k: usize) -> i64 {
        self.sums[k] >> 4
    }
}

/// S, the peak and the after-peak trackers of C.6, with the two small ring buffers.
#[derive(Clone)]
struct Tracker {
    s: i64,
    k_star: usize,
    n_star: usize,
    extent: u32,
    sharpness: i64,
    precursor: i64,
    drift_sum: i64,
    persistence: u32,
    persistence_open: bool,
    recovery: u32,
    recovery_open: bool,
    totals: [i64; TOTALS_RING],
    argmax: [u8; ARGMAX_RING],
    steps_seen: usize,
}

fn wrap_step(to: u8, from: u8) -> i64 {
    let d = (i64::from(to) - i64::from(from)).rem_euclid(K_I64);
    if d >= K_I64 / 2 { d - K_I64 } else { d }
}

impl Tracker {
    fn new() -> Tracker {
        Tracker {
            s: 0,
            k_star: 0,
            n_star: FIRST_OBSERVED,
            extent: 0,
            sharpness: 0,
            precursor: 0,
            drift_sum: 0,
            persistence: 0,
            persistence_open: false,
            recovery: 0,
            recovery_open: false,
            totals: [0; TOTALS_RING],
            argmax: [0; ARGMAX_RING],
            steps_seen: 0,
        }
    }

    fn ring_index(&self, back: usize) -> usize {
        // Entry written `back` steps ago (1 = previous step).
        (self.steps_seen + TOTALS_RING - back) % TOTALS_RING
    }

    /// Records step n (every step, spin-up included) and, from step 271, updates S and the
    /// descriptor state.
    fn step(&mut self, n: usize, x: &State, w: &Windows, total: i64) {
        let means: [i64; K] = core::array::from_fn(|k| w.mean(k));
        let mut arg = 0usize;
        for k in 1..K {
            if means[k] > means[arg] {
                arg = k;
            }
        }
        if n >= FIRST_OBSERVED {
            let peak = means[self.k_star];
            if n > self.n_star {
                // Persistence: consecutive steps with ē_{k*} ≥ 0.8 S.
                if self.persistence_open && peak * 5 >= self.s * 4 {
                    self.persistence += 1;
                } else {
                    self.persistence_open = false;
                }
                // Recovery: steps until ē_{k*} falls below μ_e.
                if self.recovery_open && peak >= calibration::MU_E.raw() {
                    self.recovery += 1;
                } else {
                    self.recovery_open = false;
                }
            }
            if means[arg] > self.s || n == FIRST_OBSERVED {
                self.s = means[arg];
                self.k_star = arg;
                self.n_star = n;
                self.extent = u32::try_from(means.iter().filter(|m| **m * 2 >= self.s).count()).unwrap_or(0);
                self.sharpness = (0..K).map(|k| x[(k + 1) % K].sub(x[k]).abs().raw()).max().unwrap_or(0);
                // Mean total energy over the 128 steps before n*.
                let available = self.steps_seen.min(TOTALS_RING);
                let sum: i64 = (1..=available).map(|b| self.totals[self.ring_index(b)]).sum();
                self.precursor = if available == 0 { 0 } else { sum / i64::try_from(available).unwrap_or(1) };
                // Drift: signed argmax steps over the 64 steps ending at n*.
                let have = self.steps_seen.min(ARGMAX_RING);
                let mut sum = 0i64;
                let mut later = u8::try_from(arg).unwrap_or(0);
                for b in 1..=have {
                    let earlier = self.argmax[(self.steps_seen + ARGMAX_RING - b) % ARGMAX_RING];
                    sum += wrap_step(later, earlier);
                    later = earlier;
                }
                self.drift_sum = sum;
                self.persistence = 0;
                self.persistence_open = true;
                self.recovery = 0;
                self.recovery_open = true;
            }
        }
        self.totals[self.steps_seen % TOTALS_RING] = total;
        self.argmax[self.steps_seen % ARGMAX_RING] = u8::try_from(arg).unwrap_or(0);
        self.steps_seen += 1;
    }

    fn descriptor(&self) -> [Fx32; swanomaly_primitives::params::DESCRIPTOR_MAX] {
        use calibration::{MU_S, MU_TOT, S_S, S_TOT};
        let s = Fx64::from_raw(self.s);
        let angle = Fx64::TWO_PI.mul_int(i64::try_from(self.k_star).unwrap_or(0)).div_int(K_I64);
        let timing = Fx64::from_int(i32::try_from(self.n_star - FIRST_OBSERVED).unwrap_or(0)).div_int(TIMING_SPAN);
        let mut d = [Fx32::ZERO; swanomaly_primitives::params::DESCRIPTOR_MAX];
        d[0] = tanh(s.sub(MU_S).div(S_S.mul_int(4))).to_fx32();
        d[1] = sin(angle).to_fx32();
        d[2] = cos(angle).to_fx32();
        d[3] = timing.to_fx32();
        d[4] = Fx64::from_int(i32::try_from(self.persistence).unwrap_or(i32::MAX)).div_int(64).min(Fx64::ONE).to_fx32();
        d[5] = Fx64::from_int(i32::try_from(self.extent).unwrap_or(0)).div_int(K_I64).to_fx32();
        d[6] = Fx64::from_int(i32::try_from(self.drift_sum).unwrap_or(0)).div_int(DRIFT_SPAN).to_fx32();
        d[7] = tanh(Fx64::from_raw(self.precursor).sub(MU_TOT).div(S_TOT.mul_int(4))).to_fx32();
        d[8] = tanh(Fx64::from_raw(self.sharpness).div_int(20)).to_fx32();
        d[9] = Fx64::from_int(i32::try_from(self.recovery).unwrap_or(i32::MAX)).div_int(256).min(Fx64::ONE).to_fx32();
        d
    }
}

fn checkpoint(n: usize, x: &State, running_max: i64) -> Result<Checkpoint, SimError> {
    let mut bytes = [0u8; CHECKPOINT_BYTES];
    bytes[..4].copy_from_slice(&u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
    for k in 0..K {
        bytes[4 + 2 * k..6 + 2 * k].copy_from_slice(&x[k].to_q8_8_round().to_le_bytes());
    }
    bytes[4 + 2 * K..].copy_from_slice(&running_max.to_le_bytes());
    Checkpoint::from_slice(&bytes)
}

/// The whole attempt; `perturb` selects robustness variant j (1 to 8), its size, and the step
/// before which it is applied (0 in the protocol: before step 0).
fn simulate(
    seed: &[u8; 32],
    perturb: Option<(u16, Fx64, usize)>,
    out: &mut Outcome<CHECKPOINTS>,
    sink: &mut dyn TraceSink,
) -> Result<usize, SimError> {
    let mut ic = Prng::substream(seed, 0);
    let mut noise = Prng::substream(seed, 1);
    let mut x: State = core::array::from_fn(|_| F.add(EPS_IC.mul(ic.uniform_symmetric())));
    let apply = |x: &mut State| {
        if let Some((j, eps, _)) = perturb {
            let mut signs = Prng::substream(seed, 16 + u64::from(j));
            for v in x.iter_mut() {
                *v = if signs.next_u32() & 1 == 1 { v.add(eps) } else { v.sub(eps) };
            }
        }
    };
    let at = perturb.map(|(_, _, at)| at);
    let mut budget = StepBudget::new(N as u64);
    let mut windows = Windows::new();
    let mut tracker = Tracker::new();
    for n in 0..N {
        if at == Some(n) {
            apply(&mut x);
        }
        budget.charge()?;
        rk4_step(&mut x);
        add_noise(&mut x, &mut noise);
        bound(&mut x);
        let total = windows.push(&x);
        tracker.step(n, &x, &windows, total);
        sink.step(u32::try_from(n).unwrap_or(u32::MAX), &x);
        if (n + 1) % CHECKPOINT_EVERY == 0 {
            out.checkpoints[(n + 1) / CHECKPOINT_EVERY - 1] = checkpoint(n, &x, tracker.s)?;
        }
    }
    out.extreme_s = Fx64::from_raw(tracker.s);
    out.descriptor = tracker.descriptor();
    Ok(tracker.n_star)
}

/// The ATM-11 v1 reference simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Atm11;

impl Simulator<CHECKPOINTS> for Atm11 {
    const TABLE_ID: u32 = 1011;
    const VERSION: u32 = 1;
    const DESCRIPTOR_LEN: usize = 10;
    /// Lorenz-96 at F = 8 is chaotic; the signed TDD §7 (option B) uses the checkpoint rule only.
    const DYNAMICS: Dynamics = Dynamics::Chaotic;

    fn run(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        simulate(seed, None, out, &mut NoTrace).map(|_| ())
    }

    fn run_traced(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>, sink: &mut dyn TraceSink) -> Result<(), SimError> {
        simulate(seed, None, out, sink).map(|_| ())
    }

    /// TDD §7 (option B, signed 2026-11-23): the unperturbed attempt gives n*, the step of the
    /// maximum of S; the variant reruns the attempt and adds ±[`EPS_ROBUST`] just before step
    /// n* − [`ROBUST_LEAD`] (step 0 if that is negative).
    fn run_perturbed(seed: &[u8; 32], k: u16, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        if !(1..=8).contains(&k) {
            return Err(SimError::Unsupported);
        }
        let mut base = Outcome::<CHECKPOINTS>::default();
        let n_star = simulate(seed, None, &mut base, &mut NoTrace)?;
        base.wipe();
        simulate(seed, Some((k, EPS_ROBUST, n_star.saturating_sub(ROBUST_LEAD))), out, &mut NoTrace).map(|_| ())
    }
}

/// Research only (an internal working paper): robustness variant `k` with a
/// perturbation of size `eps` applied before an absolute step `at`, to measure how persistence
/// depends on both. Never used by mining, verification or the Validation Lab; with `EPS_ROBUST`
/// and `at = n* − ROBUST_LEAD` it gives `run_perturbed`.
pub fn run_perturbed_with(
    seed: &[u8; 32],
    k: u16,
    eps: Fx64,
    at: usize,
    out: &mut Outcome<CHECKPOINTS>,
) -> Result<(), SimError> {
    if !(1..=8).contains(&k) || at >= N {
        return Err(SimError::Unsupported);
    }
    simulate(seed, Some((k, eps, at)), out, &mut NoTrace).map(|_| ())
}

/// Statistics of one attempt used by the calibration campaign (§9.7): S, and the means the
/// descriptor normalises with (total energy and windowed local energy over steps 271..2047).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunStats {
    /// S, Q32.32 raw.
    pub s: i64,
    /// Mean total energy over the observed steps, Q32.32 raw.
    pub mean_total: i64,
    /// Mean windowed local energy over sites and observed steps, Q32.32 raw.
    pub mean_windowed: i64,
}

/// Runs an attempt and returns its calibration statistics (private platform only).
pub fn run_stats(seed: &[u8; 32]) -> Result<RunStats, SimError> {
    let mut ic = Prng::substream(seed, 0);
    let mut noise = Prng::substream(seed, 1);
    let mut x: State = core::array::from_fn(|_| F.add(EPS_IC.mul(ic.uniform_symmetric())));
    let mut windows = Windows::new();
    let (mut s, mut total_sum, mut windowed_sum) = (0i64, 0i128, 0i128);
    for n in 0..N {
        rk4_step(&mut x);
        add_noise(&mut x, &mut noise);
        bound(&mut x);
        let total = windows.push(&x);
        if n >= FIRST_OBSERVED {
            total_sum += i128::from(total);
            for k in 0..K {
                let m = windows.mean(k);
                windowed_sum += i128::from(m);
                s = s.max(m);
            }
        }
    }
    let steps = (N - FIRST_OBSERVED) as i128;
    Ok(RunStats {
        s,
        mean_total: i64::try_from(total_sum / steps).unwrap_or(i64::MAX),
        mean_windowed: i64::try_from(windowed_sum / (steps * K as i128)).unwrap_or(i64::MAX),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(i: u32) -> [u8; 32] {
        swanomaly_consensus_free_golden_seed(1011, 1, i)
    }

    /// Golden seed of C.12 without depending on swanomaly-consensus.
    fn swanomaly_consensus_free_golden_seed(table_id: u32, version: u32, i: u32) -> [u8; 32] {
        swanomaly_primitives::hash::tagged_hash_parts(
            swanomaly_primitives::tags::GOLDEN,
            &[&table_id.to_le_bytes(), &version.to_le_bytes(), &i.to_le_bytes()],
        )
    }

    #[test]
    fn constants_match_c8() {
        // Real value × 2^32 rounded to nearest (Appendix C.8).
        assert_eq!(F.raw(), 8 << 32);
        assert_eq!(DT.raw(), 214_748_365);
        assert_eq!(HALF_DT.raw(), 107_374_182);
        assert_eq!(DT_SIXTH.raw(), 35_791_394);
        assert_eq!(SIGMA_SQRT_DT.raw(), 288_115_165);
        assert_eq!(EPS_IC.raw(), 42_949_673);
        assert_eq!(EPS_ROBUST.raw(), 34_360);
        assert_eq!((CHECKPOINTS, CHECKPOINT_BYTES, CHECKPOINTS * CHECKPOINT_BYTES), (64, 92, 5_888));
    }

    #[test]
    fn run_is_deterministic_and_traced_runs_agree() {
        struct Count(u32);
        impl TraceSink for Count {
            fn step(&mut self, _step: u32, state: &[Fx64]) {
                assert_eq!(state.len(), K);
                self.0 += 1;
            }
        }
        let (mut a, mut b, mut c) = (Outcome::default(), Outcome::default(), Outcome::default());
        Atm11::run(&seed(0), &mut a).unwrap();
        Atm11::run(&seed(0), &mut b).unwrap();
        let mut sink = Count(0);
        Atm11::run_traced(&seed(0), &mut c, &mut sink).unwrap();
        assert_eq!(sink.0, u32::try_from(N).unwrap());
        assert_eq!(a.trace_digest(), b.trace_digest());
        assert_eq!(a.trace_digest(), c.trace_digest());
        assert_eq!((a.extreme_s, a.descriptor), (c.extreme_s, c.descriptor));
        assert!(a.extreme_s > Fx64::ZERO);
        assert!(a.checkpoints.iter().all(|cp| cp.as_bytes().len() == CHECKPOINT_BYTES));
        let mut other = Outcome::default();
        Atm11::run(&seed(1), &mut other).unwrap();
        assert_ne!(a.trace_digest(), other.trace_digest());
        // S agrees with the calibration statistics path.
        assert_eq!(run_stats(&seed(0)).unwrap().s, a.extreme_s.raw());
    }

    #[test]
    fn robustness_variants_differ_but_stay_close() {
        let (mut base, mut v1) = (Outcome::default(), Outcome::default());
        Atm11::run(&seed(2), &mut base).unwrap();
        Atm11::run_perturbed(&seed(2), 1, &mut v1).unwrap();
        assert_ne!(base.trace_digest(), v1.trace_digest());
        assert_eq!(Atm11::run_perturbed(&seed(2), 9, &mut v1), Err(SimError::Unsupported));
        // Option B (TDD §7): the variant perturbs ROBUST_LEAD steps before the unperturbed n*.
        let mut w = Outcome::default();
        let n_star = simulate(&seed(2), None, &mut w, &mut NoTrace).unwrap();
        assert!(n_star >= FIRST_OBSERVED);
        Atm11::run_perturbed(&seed(2), 3, &mut v1).unwrap();
        run_perturbed_with(&seed(2), 3, EPS_ROBUST, n_star - ROBUST_LEAD, &mut w).unwrap();
        assert_eq!(v1.trace_digest(), w.trace_digest());
        // The checkpoints before the perturbation match the unperturbed run.
        let first_changed = (n_star - ROBUST_LEAD) / CHECKPOINT_EVERY;
        assert_eq!(base.checkpoints[..first_changed], v1.checkpoints[..first_changed]);
        // Deterministic.
        Atm11::run_perturbed(&seed(2), 3, &mut w).unwrap();
        assert_eq!(v1.trace_digest(), w.trace_digest());
        assert_eq!(run_perturbed_with(&seed(2), 0, EPS_ROBUST, 0, &mut w), Err(SimError::Unsupported));
        assert_eq!(ROBUST_LEAD, 158);
    }

    #[test]
    fn descriptor_dimensions_are_in_range() {
        let mut o = Outcome::default();
        for i in 0..4 {
            Atm11::run(&seed(i), &mut o).unwrap();
            for (j, d) in o.descriptor.iter().enumerate() {
                let r = d.raw();
                if j < Atm11::DESCRIPTOR_LEN {
                    assert!((-65_536..=65_536).contains(&r), "dimension {} out of [-1, 1]: {r}", j + 1);
                } else {
                    assert_eq!(r, 0, "unused dimension {}", j + 1);
                }
            }
        }
    }
}
