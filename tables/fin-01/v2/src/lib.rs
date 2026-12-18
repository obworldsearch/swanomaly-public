//! # FIN-01 v2 — Market crash, scale-mixture demand noises (reference simulator)
//!
//! Implements an internal working paper, signed by the founder on 2026-12-16 (ADR 0152). It is v1 with one change: the two
//! daily demand noises are scale mixtures (see below). **Not yet in the launch set:** the calibration file is still v1's, the scale `s_D` of descriptor 5 is v1's, and
//! the golden vectors are not generated.
//!
//! **Safety class P.** A stylised synthetic index with two aggregate trader groups; no real market, instrument,
//! exchange or institution; no trading strategy is optimised or reported (TDD §10).
//!
//! - Model (TDD §2): the DCA-HPM structural stochastic volatility model of Franke & Westerhoff (2012) with the working
//!   paper's Table 1 values (φ 0.12, χ 1.50, α₀ −0.327, α_n 1.79, α_p 18.43, σ_f 0.758, σ_c 2.087, μ 0.01, β 1): a log
//!   price moved by the shares-weighted demands of fundamentalists (mean-reverting to p* = 0) and chartists (trend
//!   following), shares by a discrete choice on an attractiveness with herding, predisposition and misalignment.
//! - Discretisation (TDD §3): 768 daily steps (days 0 … 767): a spin-up of 512 days, then a window of 256 days; 64
//!   checkpoints of 60 bytes, one every 4 days of the window.
//! - Randomness (TDD §4, v2): substream 1 the fundamentalist noise `ε^f_t`, substream 2 the chartist noise `ε^c_t`, one **scale-mixture** draw per day
//!   each (a standard normal, times 3 with probability 0.02, times `1/sqrt(1.16)` so the variance is v1's; convention 6); substream 16 + j the robustness variant j (every uniform behind substreams 1 and 2 shifted by ε
//!   times an independent uniform, modulo 1, before the normal transform).
//! - S (TDD §5): the largest one-day fall in the window, `−min_t 100 (p_t − p_{t−1})`, percent, Q32.32.
//!
//! **Conventions fixed here (the TDD leaves them open; all in `README.md`):**
//! 1. Normals: day `t` uses the pair `t / 2` of `normal_pair` on each substream, its first normal for even `t` and its
//!    second for odd `t` (the TDD says "the shared inverse-CDF table"; Box–Muller is the shared normal of the engines).
//! 2. Order of a day `t`: `p_t = p_{t−1} + μ (n^f_{t−1} d^f_{t−1} + n^c_{t−1} d^c_{t−1})`; `n^f_t` from `a_{t−1}`; `a_t`;
//!    then the demands `d^f_t`, `d^c_t` with the noises of day `t`. Day 0: `p_0 = p_{−1} = p*`, `a_{−1} = α₀`.
//! 3. The logistic argument is clamped to ±20, not ±40: `e^40` does not fit Q32.32 (`e^20` = 4.9 × 10⁸ does).
//! 4. Recovery: the first day after the crash day on which `p` is back at or above `p_{t*−1}`; 256 if never in the window.
//! 5. The scale `s_D` of descriptor 5 is a constant measured by the ensemble test (README), not a calibration-file value. **In v2 it was measured again on 2026-12-16** (9.18 %,
//!    an internal working paper).
//! 6. (v2) Per substream and per pair of days: the two words of `normal_pair`, then one choice word for day `t` and one for day `t + 1`. A day's draw is its normal
//!    times `s`, times 3 when its choice word is below `MIX_THRESHOLD`. `resume` still skips whole days, so the order is the same.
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
    reason = "indices and counts of bounded size (36 shells, 46 nodes, 768 days, 10^4 nodes) and the one-letter notation of the TDD"
)]

extern crate alloc;

use swanomaly_engines::trace::CheckpointWriter;
use swanomaly_engines::uniform::{Perturbation, PerturbationKind, UniformSource, normal_pair};
use swanomaly_fixmath::trans::{exp, ln, tanh};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::params::DESCRIPTOR_MAX;
use swanomaly_prng::Prng;
use swanomaly_tsf::{Dynamics, NoTrace, Outcome, SimError, Simulator, TraceSink};

pub mod calibration;

/// The 1,000 golden vectors of this version (§9.8).
pub const GOLDEN_V2: &str = include_str!("../golden/v2.json");

/// Spin-up days (row 18).
pub const SPIN_UP: usize = 512;
/// Window days (row 17).
pub const WINDOW: usize = 256;
/// Days per attempt.
pub const DAYS: usize = SPIN_UP + WINDOW;
/// Checkpoints per attempt (§3).
pub const CHECKPOINTS: usize = 64;
/// Days between checkpoints.
const CHECKPOINT_EVERY: usize = WINDOW / CHECKPOINTS;
/// Checkpoint size in bytes (§3): 2 + 32 + 10 + 16.
pub const CHECKPOINT_BYTES: usize = 60;
/// Descriptor dimensions (§6).
pub const DESCRIPTOR_LEN: usize = 7;

/// Robustness shift size ε (row 25). Set by the shared procedure of 2026-12-02 (an internal working paper):
/// from the shared default ε₀ = 0.05/√12 (61,992,268 / 2^32, 1 of 128 persist) halved twice; 81 of 128 events (63 %) persist.
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(15_498_067);

/// The scale of the peak-to-trough descriptor (percent), TDD row 26 `s_D`: the standard deviation of the largest
/// peak-to-trough fall over 2,048 attempts of the golden seeds of v2, 9.18 % (the `ensemble` test, README; v1: 9.21 %).
pub const S_D: Fx64 = Fx64::from_raw(39_440_118_511);

/// Table 1 values of the DCA-HPM model (rows 6–10).
fn mu() -> Fx64 {
    Fx64::from_ratio(1, 100)
}
fn phi() -> Fx64 {
    Fx64::from_ratio(12, 100)
}
fn chi() -> Fx64 {
    Fx64::from_ratio(150, 100)
}
fn alpha_0() -> Fx64 {
    Fx64::from_ratio(-327, 1_000)
}
fn alpha_n() -> Fx64 {
    Fx64::from_ratio(179, 100)
}
fn alpha_p() -> Fx64 {
    Fx64::from_ratio(1_843, 100)
}
fn sigma_f() -> Fx64 {
    Fx64::from_ratio(758, 1_000)
}
fn sigma_c() -> Fx64 {
    Fx64::from_ratio(2_087, 1_000)
}

/// `n^f = 1 / (1 + exp(−β a))` with β = 1 and the argument clamped to ±20 (convention 3).
fn share_f(a: Fx64) -> Fx64 {
    let x = a.neg().clamp(Fx64::from_int(-20), Fx64::from_int(20));
    Fx64::ONE.div(Fx64::ONE.add(exp(x)))
}

/// The market-share rule (research variant for the FIN-01 revision protocol, an internal working paper):
/// `Dca` is the table as signed (discrete choice, DCA–HPM of Franke and Westerhoff 2011, Table 1); `Tpa` is the transition probability
/// approach with the TPA–HPM row of the same Table 1. The default is `Dca`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Variant {
    /// DCA–HPM, the signed table.
    #[default]
    Dca,
    /// TPA–HPM: n^f_t = n^f_{t−1} + n^c_{t−1} π_cf(a_{t−1}) − n^f_{t−1} π_fc(a_{t−1}), π_cf = min[1, ν e^a], π_fc = min[1, ν e^−a], ν = 0.05.
    Tpa,
}

/// The parameters of a variant (Table 1 of Franke and Westerhoff 2011).
#[derive(Debug, Clone, Copy)]
struct Params {
    phi: Fx64,
    chi: Fx64,
    alpha_0: Fx64,
    alpha_n: Fx64,
    alpha_p: Fx64,
    sigma_f: Fx64,
    sigma_c: Fx64,
}

fn params(v: Variant) -> Params {
    match v {
        Variant::Dca => Params {
            phi: phi(),
            chi: chi(),
            alpha_0: alpha_0(),
            alpha_n: alpha_n(),
            alpha_p: alpha_p(),
            sigma_f: sigma_f(),
            sigma_c: sigma_c(),
        },
        Variant::Tpa => Params {
            phi: Fx64::from_ratio(18, 100),
            chi: Fx64::from_ratio(230, 100),
            alpha_0: Fx64::from_ratio(-161, 1_000),
            alpha_n: Fx64::from_ratio(130, 100),
            alpha_p: Fx64::from_ratio(1_250, 100),
            sigma_f: Fx64::from_ratio(790, 1_000),
            sigma_c: Fx64::from_ratio(190, 100),
        },
    }
}

/// The TPA update of the share of fundamentalists (ν = 0.05, argument clamped to ±20 as the logistic of the DCA).
fn tpa_share(nf: Fx64, a: Fx64) -> Fx64 {
    let nu = Fx64::from_ratio(5, 100);
    let x = a.clamp(Fx64::from_int(-20), Fx64::from_int(20));
    let pi_cf = nu.mul(exp(x)).min(Fx64::ONE);
    let pi_fc = nu.mul(exp(x.neg())).min(Fx64::ONE);
    nf.add(Fx64::ONE.sub(nf).mul(pi_cf)).sub(nf.mul(pi_fc)).clamp(Fx64::ZERO, Fx64::ONE)
}

/// What one attempt produced, beyond the outcome (calibration and validation).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunStats {
    /// S = the largest one-day fall in the window, percent, Q32.32 raw.
    pub s: i64,
    /// Window index (0 … 255) of the crash day.
    pub crash_day: u32,
    /// Largest peak-to-trough fall of the log price in the window, percent, Q32.32 raw.
    pub drawdown: i64,
    /// Days from the crash until the price is back at its pre-crash level (256 if never).
    pub recovery: u32,
    /// Mean of the return noise-free window return, unused: the mean absolute return, percent, Q32.32 raw.
    pub mean_abs_return: i64,
}

/// The attempt without its noise source.
#[derive(Clone)]
struct Core {
    day: usize,
    p: i64,
    p_prev: i64,
    nf: i64,
    a: i64,
    df: i64,
    dc: i64,
    // Window records, indexed by window day (price by window day + 1; entry 0 is day 511).
    price: [i64; WINDOW + 1],
    gross: [i64; WINDOW],
    nc: [i64; WINDOW],
    // Running trackers.
    min_return: i64,
    min_day: u16,
    peak: i64,
    drawdown: i64,
    sum_abs: i128,
    crash_gross: i64,
    variant: Variant,
    q: Params,
}

impl Core {
    fn new() -> Core {
        Core::new_variant(Variant::Dca)
    }

    fn new_variant(variant: Variant) -> Core {
        let q = params(variant);
        let nf = match variant {
            Variant::Dca => share_f(q.alpha_0),
            Variant::Tpa => Fx64::from_ratio(1, 2),
        };
        let mut core = Core {
            day: 0,
            p: 0,
            p_prev: 0,
            nf: nf.raw(),
            a: q.alpha_n.mul(nf.mul_int(2).sub(Fx64::ONE)).add(q.alpha_0).raw(),
            df: 0,
            dc: 0,
            price: [0; WINDOW + 1],
            gross: [0; WINDOW],
            nc: [0; WINDOW],
            min_return: i64::MAX,
            min_day: 0,
            peak: i64::MIN,
            drawdown: 0,
            sum_abs: 0,
            crash_gross: 0,
            variant,
            q,
        };
        // Day 0: p_0 = p_{−1} = p*; the demands of day 0 are the noises alone.
        core.demands(Fx64::ZERO, Fx64::ZERO);
        core
    }

    /// The demands of the current day from the noises `zf`, `zc` (standard normals).
    fn demands(&mut self, zf: Fx64, zc: Fx64) {
        let p = Fx64::from_raw(self.p);
        let q = self.q;
        let df = q.phi.neg().mul(p).add(q.sigma_f.mul(zf));
        let dc = q.chi.mul(p.sub(Fx64::from_raw(self.p_prev))).add(q.sigma_c.mul(zc));
        self.df = df.raw();
        self.dc = dc.raw();
    }

    /// One day t ≥ 1 with the noises of day t.
    fn advance(&mut self, zf: Fx64, zc: Fx64) {
        let nf_prev = Fx64::from_raw(self.nf);
        let nc_prev = Fx64::ONE.sub(nf_prev);
        let impact = nf_prev.mul(Fx64::from_raw(self.df)).add(nc_prev.mul(Fx64::from_raw(self.dc)));
        let p_new = Fx64::from_raw(self.p).add(mu().mul(impact));
        self.p_prev = self.p;
        self.p = p_new.raw();
        let q = self.q;
        let nf = match self.variant {
            Variant::Dca => share_f(Fx64::from_raw(self.a)),
            Variant::Tpa => tpa_share(nf_prev, Fx64::from_raw(self.a)),
        };
        self.nf = nf.raw();
        let nc = Fx64::ONE.sub(nf);
        self.a = q.alpha_n.mul(nf.sub(nc)).add(q.alpha_0).add(q.alpha_p.mul(p_new).mul(p_new)).raw();
        self.demands(zf, zc);
        self.day += 1;
        self.track(nf, nc);
    }

    /// Window bookkeeping for the day just computed (`self.day` is the day number t).
    fn track(&mut self, nf: Fx64, nc: Fx64) {
        let t = self.day;
        if t == SPIN_UP - 1 {
            self.price[0] = self.p;
        }
        if t < SPIN_UP {
            return;
        }
        let w = t - SPIN_UP;
        self.price[w + 1] = self.p;
        let g = nf.mul(Fx64::from_raw(self.df).abs()).add(nc.mul(Fx64::from_raw(self.dc).abs()));
        self.gross[w] = g.raw();
        self.nc[w] = nc.raw();
        let ret = Fx64::from_raw(self.p).sub(Fx64::from_raw(self.p_prev)).mul_int(100);
        self.sum_abs += i128::from(ret.abs().raw());
        if ret.raw() < self.min_return {
            self.min_return = ret.raw();
            self.min_day = u16::try_from(w).unwrap_or(u16::MAX);
            self.crash_gross = g.raw();
        }
        if self.p > self.peak {
            self.peak = self.p;
        }
        let fall = Fx64::from_raw(self.peak).sub(Fx64::from_raw(self.p)).mul_int(100).raw();
        self.drawdown = self.drawdown.max(fall);
    }

    fn checkpoint(&self) -> Result<swanomaly_tsf::Checkpoint, SimError> {
        CheckpointWriter::new()
            .u16(u16::try_from(self.day).unwrap_or(u16::MAX))
            .i64(self.p)
            .i64(self.p_prev)
            .i64(self.nf)
            .i64(self.a)
            .i64(self.min_return)
            .u16(self.min_day)
            .i64(self.peak)
            .i64(self.crash_gross)
            .finish()
    }

    /// Steps until day `until` (exclusive), drawing the noises from `noise`, writing checkpoints into `out`.
    fn run_to<N: DayNoise>(
        &mut self,
        until: usize,
        noise: &mut N,
        mut out: Option<&mut Outcome<CHECKPOINTS>>,
    ) -> Result<(), SimError> {
        while self.day + 1 < until.min(DAYS) {
            let (zf, zc) = noise.day();
            self.advance(zf, zc);
            if self.day >= SPIN_UP
                && (self.day - SPIN_UP) % CHECKPOINT_EVERY == CHECKPOINT_EVERY - 1
                && let Some(o) = out.as_deref_mut()
            {
                let slot = (self.day - SPIN_UP) / CHECKPOINT_EVERY;
                o.checkpoints[slot] = self.checkpoint()?;
            }
        }
        Ok(())
    }

    fn conclude(self, out: Option<&mut Outcome<CHECKPOINTS>>) -> RunStats {
        let crash = usize::from(self.min_day);
        // Recovery: days after the crash until the price is back at its pre-crash level (the price before the crash day).
        let pre = self.price[crash];
        let mut recovery = WINDOW as u32;
        for w in crash + 1..WINDOW {
            if self.price[w + 1] >= pre {
                recovery = u32::try_from(w - crash).unwrap_or(WINDOW as u32);
                break;
            }
        }
        let mean_abs = i64::try_from(self.sum_abs / WINDOW as i128).unwrap_or(0);
        let stats = RunStats {
            s: -self.min_return,
            crash_day: u32::from(self.min_day),
            drawdown: self.drawdown,
            recovery,
            mean_abs_return: mean_abs,
        };
        if let Some(o) = out {
            o.extreme_s = Fx64::from_raw(stats.s);
            o.descriptor = self.descriptor(&stats);
        }
        stats
    }

    /// The seven dimensions of TDD §6.
    fn descriptor(&self, st: &RunStats) -> [Fx32; DESCRIPTOR_MAX] {
        use calibration::{MU_S, S_S};
        let crash = st.crash_day as usize;
        let mut out = [Fx32::ZERO; DESCRIPTOR_MAX];
        out[0] = swanomaly_engines::magnitude(Fx64::from_raw(st.s), MU_S, S_S);
        let mean_gross = Fx64::from_raw(
            i64::try_from(self.gross.iter().map(|g| i128::from(*g)).sum::<i128>() / WINDOW as i128).unwrap_or(0),
        );
        let ratio = Fx64::from_raw(self.crash_gross).div(mean_gross.max(Fx64::from_raw(1))).max(Fx64::from_raw(1));
        out[1] = tanh(ln(ratio).div_int(4)).to_fx32();
        out[2] = Fx64::from_ratio(i64::from(st.recovery.min(WINDOW as u32)), WINDOW as i64)
            .clamp(Fx64::ZERO, Fx64::ONE)
            .to_fx32();
        out[3] = Fx64::from_raw(self.nc[crash]).clamp(Fx64::ZERO, Fx64::ONE).to_fx32();
        out[4] = tanh(Fx64::from_raw(st.drawdown).div(S_D.mul_int(4))).to_fx32();
        out[5] = tanh(Fx64::from_raw(self.price[crash + 1]).abs().mul_int(100).div_int(32)).to_fx32();
        out[6] = Fx64::from_ratio(i64::from(st.crash_day), WINDOW as i64).clamp(Fx64::ZERO, Fx64::ONE).to_fx32();
        out
    }
}

/// Probability of a tripled draw, p = 0.02, as a threshold on a 32-bit word: `round(0.02 * 2^32)` (TDD FIN-01 v2).
const MIX_THRESHOLD: u32 = 85_899_346;
/// Factor of a rare draw, k = 3.
const MIX_FACTOR: i64 = 3;
/// Rescaling `s = 1 / sqrt(1 - p + p k^2) = 1 / sqrt(1.16)` in Q32.32 (3,987,777,022 / 2^32), so the noise keeps the variance of v1.
const MIX_SCALE: Fx64 = Fx64::from_raw(3_987_777_022);

/// One scale-mixture draw: the normal `z` times `s`, times `k` when the word `w` is below the threshold (convention 6).
fn mixed(z: Fx64, w: u32) -> Fx64 {
    let z = z.mul(MIX_SCALE);
    if w < MIX_THRESHOLD { z.mul_int(MIX_FACTOR) } else { z }
}

/// The two noise streams of the days: one scale-mixture draw per day on each substream (convention 1, v2: see `mixed`).
trait DayNoise {
    fn day(&mut self) -> (Fx64, Fx64);
}

#[derive(Clone)]
struct Noise<A, B> {
    a: A,
    b: B,
    next_day: usize,
    held: Option<(Fx64, Fx64)>,
}

impl<A: UniformSource, B: UniformSource> Noise<A, B> {
    fn new(a: A, b: B) -> Noise<A, B> {
        Noise { a, b, next_day: 0, held: None }
    }
}

impl<A: UniformSource, B: UniformSource> DayNoise for Noise<A, B> {
    fn day(&mut self) -> (Fx64, Fx64) {
        let out = if self.next_day.is_multiple_of(2) {
            // Per stream, in this order: the normal pair, then one choice word for each of the two days (convention 6).
            let (f0, f1) = normal_pair(&mut self.a);
            let (fw0, fw1) = (self.a.next_word(), self.a.next_word());
            let (c0, c1) = normal_pair(&mut self.b);
            let (cw0, cw1) = (self.b.next_word(), self.b.next_word());
            self.held = Some((mixed(f1, fw1), mixed(c1, cw1)));
            (mixed(f0, fw0), mixed(c0, cw0))
        } else {
            self.held.take().unwrap_or((Fx64::ZERO, Fx64::ZERO))
        };
        self.next_day += 1;
        out
    }
}

/// The **complete state** of an attempt (AI plan, stage 1): the market state, the window records and the trackers, with the
/// two noise streams of the future. Private-platform code: not consensus, not the checkpoint format of TDD §3, no TDD value
/// changes.
///
/// - `advance_to` and `finish` are the attempt itself: `simulate` is `State::new` then `finish`, so a run cut at any day and
///   continued from a clone is bit-identical to the uninterrupted run.
/// - `resume` clones the state and redraws only the noises still to come: the streams of `fresh`, advanced to the same day.
///   At day 0 this is the attempt of `fresh`.
#[derive(Clone)]
pub struct State {
    core: Core,
    noise: Noise<Prng, Prng>,
}

impl State {
    /// The state at day 0 of the attempt of `seed`.
    #[must_use]
    pub fn new(seed: &[u8; 32]) -> State {
        let mut noise = Noise::new(Prng::substream(seed, 1), Prng::substream(seed, 2));
        let mut core = Core::new();
        let (zf, zc) = noise.day();
        core.demands(zf, zc);
        State { core, noise }
    }

    /// Days simulated so far (the current day number).
    #[must_use]
    pub fn day(&self) -> usize {
        self.core.day
    }

    /// The log price now, Q32.32.
    #[must_use]
    pub fn price(&self) -> Fx64 {
        Fx64::from_raw(self.core.p)
    }

    /// The share of fundamentalists now, Q32.32.
    #[must_use]
    pub fn fundamentalist_share(&self) -> Fx64 {
        Fx64::from_raw(self.core.nf)
    }

    /// The largest fall so far in the window, percent, Q32.32 (0 before the window).
    #[must_use]
    pub fn largest_fall(&self) -> Fx64 {
        if self.core.min_return == i64::MAX { Fx64::ZERO } else { Fx64::from_raw(-self.core.min_return) }
    }

    /// A copy of this state whose future noises come from `fresh`.
    #[must_use]
    pub fn resume(&self, fresh: &[u8; 32]) -> State {
        if self.core.day == 0 {
            return State::new(fresh);
        }
        let mut noise = Noise::new(Prng::substream(fresh, 1), Prng::substream(fresh, 2));
        // Days 0 … `day` already used their noises; the next noise is that of day `day + 1`.
        for _ in 0..=self.core.day {
            noise.day();
        }
        State { core: self.core.clone(), noise }
    }

    /// Simulates up to day `until` (exclusive, at most 768), writing the checkpoints of TDD §3 into `out` when given.
    pub fn advance_to(&mut self, until: usize, out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<(), SimError> {
        let State { core, noise } = self;
        core.run_to(until, noise, out)
    }

    /// Runs to the end of the attempt and returns the statistics, filling `out` when given.
    pub fn finish(mut self, mut out: Option<&mut Outcome<CHECKPOINTS>>) -> Result<RunStats, SimError> {
        self.advance_to(DAYS, out.as_deref_mut())?;
        Ok(self.core.conclude(out))
    }
}

/// As [`simulate`] without a perturbation, with another market-share rule (research: the FIN-01 revision protocol).
pub fn simulate_variant(seed: &[u8; 32], variant: Variant) -> Result<RunStats, SimError> {
    let mut noise = Noise::new(Prng::substream(seed, 1), Prng::substream(seed, 2));
    let mut core = Core::new_variant(variant);
    let (zf, zc) = noise.day();
    core.demands(zf, zc);
    core.run_to(DAYS, &mut noise, None)?;
    Ok(core.conclude(None))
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
            let (mut b1, mut b2) = (Prng::substream(seed, 1), Prng::substream(seed, 2));
            let mut noise = Noise::new(p.wrap(&mut b1), p.wrap(&mut b2));
            let mut core = Core::new();
            let (zf, zc) = noise.day();
            core.demands(zf, zc);
            let mut out = out;
            core.run_to(DAYS, &mut noise, out.as_deref_mut())?;
            Ok(core.conclude(out))
        }
    }
}

/// The FIN-01 v2 reference simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fin01;

impl Simulator<CHECKPOINTS> for Fin01 {
    const TABLE_ID: u32 = 15_001;
    const VERSION: u32 = 2;
    const DESCRIPTOR_LEN: usize = DESCRIPTOR_LEN;
    /// TDD §7.1: noise-driven (the regime switching is driven by the noises through the attractiveness).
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

/// Calibration statistics of one attempt (S, then the peak-to-trough fall for the `s_D` measurement).
pub fn run_stats(seed: &[u8; 32]) -> Result<[i64; 2], SimError> {
    let r = simulate(seed, None, None)?;
    Ok([r.s, r.drawdown])
}

/// The full statistics of one attempt (validation, private platform).
pub fn run_summary(seed: &[u8; 32]) -> Result<RunStats, SimError> {
    simulate(seed, None, None)
}

#[cfg(test)]
mod tests;
