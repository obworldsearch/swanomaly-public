//! # PHY-12 v2 — Dimuon bump search (CERN open data record 5201), reference simulator
//!
//! Implements an internal working paper (founder word of 2026-12-02: "passe directement à la v2 ... si c'est mieux"; the
//! selection rule is an internal working paper). Devnet only until the §12 check list passes.
//!
//! **Safety class P.** A toy Poisson spectrum fitted to CC0 open data; no physics claim, no search, no discovery. Neither
//! CERN nor the experiments endorse it (CERN Open Data Policy). Every public text must say so (TDD §6).
//!
//! - Model (TDD §2): 300 bins of 10 MeV from 2.0 to 5.0 GeV; independent counts `n_i ~ Poisson(mu_i)`, the means frozen in
//!   `constants.rs` (an exponential background integrated over each bin plus the J/psi and psi(2S) Gaussians, fitted once to
//!   the 2,000 events of CMS open data record 301 with the width fixed at 50 MeV).
//! - Randomness (TDD §3): substream 1 the draws, two 32-bit words per bin (a 64-bit uniform), in bin order; substream
//!   16 + j the robustness variant j (every word shifted by ε times an independent uniform, modulo 1).
//! - S (TDD §4): the largest local significance `Z = sqrt(2 (n ln(n/μ) − (n − μ)))` of an excess over the expected counts
//!   `μ`, over every window of 3 … 20 bins (5,000 windows), Q16.16 sigma stored as Q32.32.
//!
//! **Conventions fixed here (the TDD leaves them open; all in `README.md`):**
//! 1. Poisson by inversion of the cumulative law, walking from the mode with frozen `P_MODE` and `F_MODE` (Q0.64): exact for any
//!    mean, at most a few dozen steps (the means reach several hundred).
//! 2. Windows are evaluated at the bin that closes them, so the running maximum of a checkpoint is the maximum over the windows
//!    that end before it. Ties of Z: the narrowest window, then the lowest mass.
//! 3. The scan compares the deviance `D = Z²`; `sqrt` is taken once at the end.
//! 4. Checkpoints: one per 5 bins (slots 0 … 59), slots 60 … 63 repeat the final state (TDD §3 says they "hold the scan
//!    result so far").
//! 5. Descriptor 4 (windows with Z > 3) is capped at 250 and scaled to [0, 1].
//!
//! Fixed point and integers only (§9.4).

#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDD's mathematical notation")]
#![deny(clippy::float_arithmetic)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::needless_range_loop,
    reason = "indices and counts of bounded size (300 bins, 20-bin windows) and the one-letter notation of the TDD"
)]

extern crate alloc;

use swanomaly_engines::trace::CheckpointWriter;
use swanomaly_engines::uniform::{Perturbation, PerturbationKind, UniformSource};
use swanomaly_fixmath::trans::{ln, sqrt};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::hash::tagged_hash;
use swanomaly_primitives::params::DESCRIPTOR_MAX;
use swanomaly_prng::Prng;
use swanomaly_tsf::{Dynamics, NoTrace, Outcome, SimError, Simulator, TraceSink};

pub mod calibration;
mod constants;

use constants::{F_MODE, MODE, MU, MU_PREFIX, P_MODE};

/// The 1,000 golden vectors of this version (§9.8).
pub const GOLDEN_V2: &str = include_str!("../golden/v2.json");

/// Bins of 10 MeV between 2.0 and 5.0 GeV.
pub const BINS: usize = 300;
/// Narrowest and widest windows, bins.
pub const W_MIN: usize = 3;
/// Widest window, bins.
pub const W_MAX: usize = 20;
/// Checkpoints per attempt (§3).
pub const CHECKPOINTS: usize = 64;
/// Bins per checkpoint (§3): 50 MeV.
const CHECKPOINT_EVERY: usize = 5;
/// Checkpoint size in bytes: bins done (2), counts so far (2), running Z (8), start (2), width (1), hash (32).
pub const CHECKPOINT_BYTES: usize = 47;
/// Descriptor dimensions (§4).
pub const DESCRIPTOR_LEN: usize = 6;
/// Largest number of steps of the Poisson walk from the mode (a safeguard: 4,000 steps is far beyond 9 standard deviations).
const MAX_STEPS: u32 = 4_000;
/// Cap of descriptor 4, windows with Z > 3.
const Z3_CAP: u32 = 250;
/// Tag of the counts hash.
const COUNTS_TAG: &str = "swanomaly/v2/phy-12/counts";
/// Position of the J/psi in bins from 2.0 GeV: (3096.9 − 2000) / 10.
fn bin_jpsi() -> Fx64 {
    Fx64::from_ratio(10_969, 100)
}
/// Position of the psi(2S) in bins from 2.0 GeV: (3686.097 − 2000) / 10.
fn bin_psi2s() -> Fx64 {
    Fx64::from_ratio(1_686_097, 10_000)
}

/// Robustness shift size ε (row 8 of the TDD). Set by the shared procedure of 2026-12-02 (an internal working paper):
/// from the shared default ε₀ = 0.05/√12 (61,992,268 / 2^32, 12 % persist) halved three times; 70 of 128 events (55 %) persist.
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(7_749_033);

/// `D = 2 (n ln(n/μ) − (n − μ))` when `n > μ`, else 0 (Q32.32): the square of the local significance of the window.
fn deviance(n: u32, mu: Fx64) -> Fx64 {
    let nn = Fx64::from_int(i32::try_from(n).unwrap_or(i32::MAX));
    if nn <= mu {
        return Fx64::ZERO;
    }
    let l = ln(nn.div(mu));
    nn.mul(l).sub(nn.sub(mu)).mul_int(2)
}

/// The best window so far.
#[derive(Debug, Clone, Copy)]
struct Best {
    d: Fx64,
    start: u16,
    width: u8,
    n: u16,
    mu: Fx64,
}

impl Best {
    /// Whether the window `(d, start, width)` is more extreme than `self` (ties: narrower, then lower).
    fn beaten_by(&self, d: Fx64, start: usize, width: usize) -> bool {
        d > self.d || (d == self.d && (width, start) < (usize::from(self.width), usize::from(self.start)))
    }
}

/// What one attempt produced, beyond the outcome (calibration and validation).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunStats {
    /// S = largest local significance, sigma, Q32.32 raw (multiple of 2^16: Q16.16).
    pub s: i64,
    /// First bin of the maximal window.
    pub start: u32,
    /// Width of the maximal window, bins.
    pub width: u32,
    /// Observed counts in the maximal window.
    pub n: u32,
    /// Expected counts in the maximal window, Q32.32 raw.
    pub mu: i64,
    /// Windows with Z > 3 over the 5,000 windows.
    pub z3: u32,
    /// Total counts of the attempt.
    pub total: u32,
}

/// The attempt without its noise source.
#[derive(Clone)]
struct Core {
    bins: usize,
    counts: [u16; BINS],
    prefix: [u32; BINS + 1],
    best: Option<Best>,
    z3: u32,
}

impl Core {
    fn new() -> Core {
        Core { bins: 0, counts: [0; BINS], prefix: [0; BINS + 1], best: None, z3: 0 }
    }

    /// Poisson count of bin `i` by inversion of a 64-bit uniform, walking from the mode (convention 1): the cumulative law
    /// up to the mode `F_MODE` and the mode probability `P_MODE` are frozen; below the mode the walk goes down with
    /// `p_{k-1} = p_k k / μ`, above it up with `p_{k+1} = p_k μ / (k + 1)`.
    fn draw<S: UniformSource>(i: usize, src: &mut S) -> u16 {
        let hi = u64::from(src.next_word());
        let lo = u64::from(src.next_word());
        let u = u128::from((hi << 32) | lo);
        let mu = u128::from(MU[i]);
        let mut k = u128::from(MODE[i]);
        let mut p = u128::from(P_MODE[i]);
        let mut cum = u128::from(F_MODE[i]);
        if u < cum {
            // k is the smallest count whose cumulative value exceeds u: go down while the one below still does.
            while k > 0 {
                let below = cum.saturating_sub(p);
                if u >= below {
                    break;
                }
                cum = below;
                p = ((p * k) << 32) / mu;
                k -= 1;
            }
        } else {
            for _ in 0..MAX_STEPS {
                p = ((p * mu) >> 32) / (k + 1);
                if p == 0 {
                    break;
                }
                k += 1;
                cum += p;
                if u < cum {
                    break;
                }
            }
        }
        u16::try_from(k).unwrap_or(u16::MAX)
    }

    /// Draws bin `self.bins`, then evaluates the 18 windows it closes.
    fn advance<S: UniformSource>(&mut self, src: &mut S) {
        let i = self.bins;
        let c = Self::draw(i, src);
        self.counts[i] = c;
        self.prefix[i + 1] = self.prefix[i] + u32::from(c);
        self.bins = i + 1;
        let end = self.bins;
        for w in W_MIN..=W_MAX {
            if end < w {
                break;
            }
            let start = end - w;
            let n = self.prefix[end] - self.prefix[start];
            let mu = Fx64::from_raw((MU_PREFIX[end] - MU_PREFIX[start]) as i64);
            let d = deviance(n, mu);
            if d > Fx64::from_int(9) {
                self.z3 += 1;
            }
            let better = self.best.as_ref().is_none_or(|b| b.beaten_by(d, start, w));
            if better {
                self.best =
                    Some(Best { d, start: start as u16, width: w as u8, n: u16::try_from(n).unwrap_or(u16::MAX), mu });
            }
        }
    }

    fn z_now(&self) -> Fx64 {
        self.best.as_ref().map_or(Fx64::ZERO, |b| sqrt(b.d))
    }

    fn checkpoint(&self) -> Result<swanomaly_tsf::Checkpoint, SimError> {
        let (start, width) = self.best.as_ref().map_or((0, 0), |b| (b.start, b.width));
        let bytes: [u8; 2 * BINS] = {
            let mut out = [0u8; 2 * BINS];
            for i in 0..self.bins {
                out[2 * i..2 * i + 2].copy_from_slice(&self.counts[i].to_le_bytes());
            }
            out
        };
        CheckpointWriter::new()
            .u16(u16::try_from(self.bins).unwrap_or(u16::MAX))
            .u16(u16::try_from(self.prefix[self.bins]).unwrap_or(u16::MAX))
            .i64(self.z_now().raw())
            .u16(start)
            .u8(width)
            .bytes(&tagged_hash(COUNTS_TAG, &bytes[..2 * self.bins]))
            .finish()
    }

    /// Draws until `until` bins are done (at most 300), writing checkpoints into `out`.
    fn run_to<S: UniformSource>(
        &mut self,
        until: usize,
        src: &mut S,
        mut out: Option<&mut Outcome<CHECKPOINTS>>,
    ) -> Result<(), SimError> {
        while self.bins < until.min(BINS) {
            self.advance(src);
            if self.bins.is_multiple_of(CHECKPOINT_EVERY)
                && let Some(o) = out.as_deref_mut()
            {
                let slot = self.bins / CHECKPOINT_EVERY - 1;
                o.checkpoints[slot] = self.checkpoint()?;
            }
        }
        Ok(())
    }

    fn conclude(&self, out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<RunStats, SimError> {
        let best = self.best.ok_or(SimError::Unsupported)?;
        // Q16.16: truncate the square root to a multiple of 2^16 raw.
        let s = sqrt(best.d).raw() & !0xFFFF;
        let stats = RunStats {
            s,
            start: u32::from(best.start),
            width: u32::from(best.width),
            n: u32::from(best.n),
            mu: best.mu.raw(),
            z3: self.z3,
            total: self.prefix[BINS],
        };
        if let Some(o) = out {
            o.extreme_s = Fx64::from_raw(s);
            o.descriptor = Self::descriptor(&stats);
            // Slots 60 … 63 repeat the final state (convention 4).
            let last = self.checkpoint()?;
            for slot in BINS / CHECKPOINT_EVERY..CHECKPOINTS {
                o.checkpoints[slot] = last;
            }
        }
        Ok(stats)
    }

    /// The six dimensions of TDD §4.
    fn descriptor(st: &RunStats) -> [Fx32; DESCRIPTOR_MAX] {
        use calibration::{MU_S, S_S};
        let one = Fx64::ONE;
        let mut out = [Fx32::ZERO; DESCRIPTOR_MAX];
        out[0] = swanomaly_engines::magnitude(Fx64::from_raw(st.s), MU_S, S_S);
        // Centre of the maximal window in bins from 2.0 GeV, twice: 2 start + width.
        let centre2 = Fx64::from_int(i32::try_from(2 * st.start + st.width).unwrap_or(0));
        out[1] = centre2.div_int(2 * BINS as i64).clamp(Fx64::ZERO, one).to_fx32();
        out[2] = Fx64::from_ratio(i64::from(st.width) - W_MIN as i64, (W_MAX - W_MIN) as i64)
            .clamp(Fx64::ZERO, one)
            .to_fx32();
        out[3] = Fx64::from_ratio(i64::from(st.z3.min(Z3_CAP)), i64::from(Z3_CAP)).clamp(Fx64::ZERO, one).to_fx32();
        let excess = Fx64::from_int(i32::try_from(st.n).unwrap_or(0)).sub(Fx64::from_raw(st.mu));
        out[4] = excess.div_int(20).clamp(Fx64::ZERO, one).to_fx32();
        let centre = centre2.div_int(2);
        let d1 = centre.sub(bin_jpsi()).abs();
        let d2 = centre.sub(bin_psi2s()).abs();
        // Distance in bins over 100 bins = 1 GeV.
        out[5] = d1.min(d2).div_int(100).clamp(Fx64::ZERO, one).to_fx32();
        out
    }
}

/// The **complete state** of an attempt (AI plan, stage 1): the counts drawn so far, the running scan and the noise stream of
/// the future. Private-platform code: not consensus, not the checkpoint format of TDD §3, no TDD value changes.
///
/// - `advance_to` and `finish` are the attempt itself: `simulate` is `State::new` then `finish`, so a run cut at any bin and
///   continued from a clone is bit-identical to the uninterrupted run.
/// - `resume` clones the state and redraws only the bins still to come, from the stream of `fresh` advanced to the same bin.
///   At bin 0 this is the attempt of `fresh`.
#[derive(Clone)]
pub struct State {
    core: Core,
    noise: Prng,
}

impl State {
    /// The state before any bin of the attempt of `seed`.
    #[must_use]
    pub fn new(seed: &[u8; 32]) -> State {
        State { core: Core::new(), noise: Prng::substream(seed, 1) }
    }

    /// Bins drawn so far.
    #[must_use]
    pub fn bins(&self) -> usize {
        self.core.bins
    }

    /// The largest local significance so far, sigma, Q32.32 (0 before the first window).
    #[must_use]
    pub fn largest_z(&self) -> Fx64 {
        self.core.z_now()
    }

    /// Counts drawn so far.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.core.prefix[self.core.bins]
    }

    /// A copy of this state whose future bins come from `fresh`.
    #[must_use]
    pub fn resume(&self, fresh: &[u8; 32]) -> State {
        let mut noise = Prng::substream(fresh, 1);
        for _ in 0..2 * self.core.bins {
            noise.next_word();
        }
        State { core: self.core.clone(), noise }
    }

    /// Draws up to bin `until` (exclusive, at most 300), writing the checkpoints of TDD §3 into `out` when given.
    pub fn advance_to(&mut self, until: usize, out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<(), SimError> {
        let State { core, noise } = self;
        core.run_to(until, noise, out)
    }

    /// Runs to the end of the attempt and returns the statistics, filling `out` when given.
    pub fn finish(mut self, mut out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<RunStats, SimError> {
        self.advance_to(BINS, out.as_deref_mut())?;
        self.core.conclude(out)
    }
}

/// Runs one attempt. `perturb` is a robustness variant (j, ε). Fills `out` when given.
pub fn simulate(
    seed: &[u8; 32],
    perturb: Option<(u16, Fx64)>,
    out: Option<&mut Outcome<CHECKPOINTS>>,
) -> Result<RunStats, SimError> {
    match perturb {
        None => State::new(seed).finish(out),
        Some((j, eps)) => {
            let p = Perturbation::new(seed, j, eps, PerturbationKind::Shift).map_err(|_| SimError::Unsupported)?;
            let mut base = Prng::substream(seed, 1);
            let mut src = p.wrap(&mut base);
            let mut core = Core::new();
            let mut out = out;
            core.run_to(BINS, &mut src, out.as_deref_mut())?;
            core.conclude(out)
        }
    }
}

/// The PHY-12 v2 reference simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Phy12;

impl Simulator<CHECKPOINTS> for Phy12 {
    const TABLE_ID: u32 = 23_012;
    const VERSION: u32 = 2;
    const DESCRIPTOR_LEN: usize = DESCRIPTOR_LEN;
    /// TDD §5 (ADR 0048): noise-driven, independent Poisson counts, nothing deterministic to perturb.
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

/// Calibration statistics of one attempt: S, then the number of windows above 3 sigma.
pub fn run_stats(seed: &[u8; 32]) -> Result<[i64; 2], SimError> {
    let r = simulate(seed, None, None)?;
    Ok([r.s, i64::from(r.z3)])
}

/// The full statistics of one attempt (validation, private platform).
pub fn run_summary(seed: &[u8; 32]) -> Result<RunStats, SimError> {
    simulate(seed, None, None)
}

#[cfg(test)]
mod tests;
