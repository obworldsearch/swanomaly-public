//! # ATM-03 v2 — Extreme rainfall (reference simulator)
//!
//! Version 2 is the simulator of v1 unchanged (ADR 0163): only the version number, the golden vectors
//! (seeded by table and version) and the calibration curve (a campaign of 10^6 attempts on the v2
//! seeds) differ. The text below is v1's and applies to both.
//!
//! Implements an internal working paper, signed under the
//! founder's delegation (ADR 0055) with the recommendations of `DECISIONS-batch1.md`. Until the
//! whole master brief §2 check list passes, the table runs on devnet only (see `manifest.toml`).
//!
//! - Rain (TDD §2.2): two superposed space–time Neyman–Scott processes of Cowpertwait et al.
//!   (2013, Sect. 2.2, Table 2, July): storm discs of radius Exp(φ_s), cells as discs of radius
//!   Exp(φ_c) with a lag Exp(β_i), a lifetime Exp(η_i) and an intensity Exp with mean θ; rain at a
//!   point is the sum of the active cells whose disc and whose storm disc both cover it.
//! - Temperature (TDD §2.3): the daily Tmax generator of the same paper (Eqs. 3–4, Table 4), central
//!   region, altitude 0 m, day of year t (1 January = 1), AR(4) started from 0 sixty days before.
//! - Domain (O-3): 32 × 32 grid points 2 km apart, buffers 250 km (storms) and 20 km (cells).
//! - Run (O-4): spin-up hours −240 … −1, observed hours 0 … 767 (1 July 00:00 to 2 August 00:00).
//! - S (TDD §5): the largest 24-hour accumulation over grid points and hours 23 … 767.
//! - v1 has no temperature scaling of cell intensity (α = 0, decision 5).
//!
//! Every frozen constant is the value of the TDD × 2^32 rounded to nearest, computed with exact
//! rational arithmetic (TDD §8; the derivation is in `README.md`). Points the TDD leaves to the
//! implementation are fixed here and listed in `README.md` for the domain reviewer.

#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDD's mathematical notation (A_24, φ_s, Cal_t(b))")]
#![deny(clippy::float_arithmetic)]
#![allow(clippy::indexing_slicing)]

extern crate alloc;

pub mod calibration;

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use swanomaly_engines::trace::CheckpointWriter;
use swanomaly_engines::uniform::unit_exponential;
use swanomaly_fixmath::trans::{cos, sin, sqrt, tanh};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_prng::Prng;
use swanomaly_tsf::{Checkpoint, Dynamics, NoTrace, Outcome, SimError, Simulator, StepBudget, TraceSink};

/// The 1,000 golden vectors of this version (§9.8).
pub const GOLDEN_V2: &str = include_str!("../golden/v2.json");

/// Grid points per side (O-3).
pub const NG: usize = 32;
/// Grid points.
pub const POINTS: usize = NG * NG;
/// Side of the domain, km (32 × 2 km).
pub const SIDE_KM: i32 = 64;
/// Storm buffer b_s, km (O-3).
pub const STORM_BUFFER_KM: i32 = 250;
/// Cell buffer b_c, km (O-3).
pub const CELL_BUFFER_KM: i32 = 20;
/// Spin-up hours before the observed run (O-4).
pub const SPIN_UP_HOURS: i32 = 240;
/// Observed hours (O-4): 32 days.
pub const HOURS: usize = 768;
/// Window of S, hours.
pub const WINDOW: usize = 24;
/// First hour that ends a full 24-hour window.
pub const FIRST_OBSERVED: usize = WINDOW - 1;
/// Observed days.
pub const DAYS: usize = HOURS / 24;
/// Day of year of observed day 0 (1 July in a 365-day year; row 25, day of year, 1 January = 1).
pub const FIRST_DAY_OF_YEAR: i64 = 182;
/// Days of July, for the deterministic mean Tmax T̄.
pub const JULY_DAYS: i64 = 31;
/// Days of the temperature series before day 0 (TDD §2.5).
pub const TEMP_SPIN_UP_DAYS: usize = 60;
/// Hours between checkpoints.
pub const CHECKPOINT_EVERY: usize = 12;
/// Checkpoints per attempt.
pub const CHECKPOINTS: usize = HOURS / CHECKPOINT_EVERY;
/// Blocks per side of the checkpoint block maxima (8 × 8 blocks of 4 × 4 points).
pub const BLOCKS: usize = 8;
/// Checkpoint size: hour `u32`, S `i64`, Tmax `i32`, storms `u32`, 64 block maxima `u16`.
pub const CHECKPOINT_BYTES: usize = 4 + 8 + 4 + 4 + 2 * BLOCKS * BLOCKS;

/// Mean storm inter-arrival time of type 1, hours: 2π / (λ1 φ_s² A_ext), A_ext = 564² km².
pub const MEAN_GAP_1: Fx64 = Fx64::from_raw(1_410_319_046_524);
/// Mean storm inter-arrival time of type 2, hours.
pub const MEAN_GAP_2: Fx64 = Fx64::from_raw(39_458_384_876);
/// Cell density ζ_c = ν φ_c² / (2π), km⁻².
pub const ZETA_C: Fx64 = Fx64::from_raw(829_335_844);
/// 1 / φ_s, km.
pub const INV_PHI_S: Fx64 = Fx64::from_raw(218_018_644_467);
/// 1 / φ_c, km.
pub const INV_PHI_C: Fx64 = Fx64::from_raw(18_122_224_878);
/// 1 / β1, hours.
pub const INV_BETA_1: Fx64 = Fx64::from_raw(183_545_610_940);
/// 1 / β2, hours.
pub const INV_BETA_2: Fx64 = Fx64::from_raw(10_657_487_087);
/// 1 / η1, hours.
pub const INV_ETA_1: Fx64 = Fx64::from_raw(1_020_182_256);
/// 1 / η2, hours.
pub const INV_ETA_2: Fx64 = Fx64::from_raw(110_127_367);
/// θ, mean cell intensity, mm h⁻¹.
pub const THETA: Fx64 = Fx64::from_raw(89_335_319_757);
/// √3.7, standard deviation of w_t.
pub const SD_W: Fx64 = Fx64::from_raw(8_261_534_547);
/// AR(4) coefficients of a_t.
pub const AR: [Fx64; 4] = [
    Fx64::from_raw(3_307_124_818),
    Fx64::from_raw(-558_345_748),
    Fx64::from_raw(317_827_580),
    Fx64::from_raw(167_503_725),
];
/// Seasonal sine coefficient of PC1.
pub const SEAS_SIN: Fx64 = Fx64::from_raw(9_019_431_322);
/// Seasonal cosine coefficient of PC1.
pub const SEAS_COS: Fx64 = Fx64::from_raw(20_186_346_291);
/// Tmax intercept (central region), °C.
pub const TMAX_0: Fx64 = Fx64::from_raw(82_892_868_813);
/// Tmax coefficient of PC1, °C.
pub const TMAX_PC1: Fx64 = Fx64::from_raw(-6_356_551_598);
/// Tmax coefficient of daily rain, °C mm⁻¹.
pub const TMAX_RAIN: Fx64 = Fx64::from_raw(-12_154_757);
/// 2π / 365.
pub const ANGLE_PER_DAY: Fx64 = Fx64::from_raw(73_934_453);
/// Robustness size ε = 0.05 (shared default of the batch decision sheets).
pub const EPS_ROBUST: Fx64 = Fx64::from_raw(214_748_365);
/// Storm caps, mean + 10 standard deviations of the Poisson count over 1,008 h (O-6):
/// ⌈3.0698 + 10 √3.0698⌉ and ⌈109.719 + 10 √109.719⌉.
pub const STORM_CAP: [usize; 2] = [21, 215];
/// Area threshold of descriptor 2, mm (catalogue).
pub const AREA_THRESHOLD_MM: i64 = 100;
/// Truncation of the robustness normals, ±3.
const XI_CLIP: Fx64 = Fx64::from_int(3);
/// Upper bound on generated cells, a safety net that the caps keep out of reach.
const CELL_BUDGET: u64 = 700_000;

const MEAN_GAP: [Fx64; 2] = [MEAN_GAP_1, MEAN_GAP_2];
const INV_BETA: [Fx64; 2] = [INV_BETA_1, INV_BETA_2];
const INV_ETA: [Fx64; 2] = [INV_ETA_1, INV_ETA_2];
/// First cell substream of each type: 2²⁰ · i (TDD §4).
const CELL_STREAM: [u64; 2] = [1 << 20, 1 << 21];

/// A storm: origin time (h), centre (km), radius (km).
#[derive(Debug, Clone, Copy)]
struct Storm {
    t: Fx64,
    x: Fx64,
    y: Fx64,
    r: Fx64,
}

/// Grid coordinate of index i, km: (i + ½) × 2 = 2i + 1.
fn grid_coord(i: usize) -> Fx64 {
    Fx64::from_int(i32::try_from(2 * i + 1).unwrap_or(0))
}

fn square(v: Fx64) -> Fx64 {
    v.mul(v)
}

/// Storms of one type in time order (TDD §4): for each, the inter-arrival time, then x, y and the
/// radius, from substream 1 or 2. Returns the storms and whether the cap truncated the list.
fn storms(seed: &[u8; 32], ty: usize) -> (Vec<Storm>, bool) {
    let mut src = Prng::substream(seed, 1 + ty as u64);
    let side = Fx64::from_int(SIDE_KM + 2 * STORM_BUFFER_KM);
    let lo = Fx64::from_int(-STORM_BUFFER_KM);
    let end = Fx64::from_int(i32::try_from(HOURS).unwrap_or(0));
    let mut t = Fx64::from_int(-SPIN_UP_HOURS);
    let mut out = Vec::with_capacity(STORM_CAP[ty]);
    loop {
        t = t.add(MEAN_GAP[ty].mul(unit_exponential(&mut src)));
        if t >= end {
            return (out, false);
        }
        if out.len() == STORM_CAP[ty] {
            return (out, true);
        }
        let x = lo.add(side.mul(src.unit_closed_open()));
        let y = lo.add(side.mul(src.unit_closed_open()));
        let r = INV_PHI_S.mul(unit_exponential(&mut src));
        out.push(Storm { t, x, y, r });
    }
}

/// Hourly bins r(p, h), Q16.16 mm, one row of `POINTS` values per hour, observed hours only.
///
/// A row is shared (copy on write) between the clones of a state: a clone costs one pointer per hour, and a row is
/// copied only when a storm deposits rain in it. The values are exactly those of the flat array this replaced
/// (additions commute), so every golden vector and every statistic is unchanged; only the memory of the complete
/// states that the rare-event algorithms keep by the thousand is smaller (3 MB per state before, a few hundred kB after).
#[derive(Clone)]
struct Bins(Vec<Arc<Vec<i32>>>);

impl Bins {
    fn new() -> Bins {
        let zero = Arc::new(vec![0i32; POINTS]);
        Bins(vec![zero; HOURS])
    }

    fn get(&self, h: usize, p: usize) -> i32 {
        self.0[h][p]
    }

    fn row_mut(&mut self, h: usize) -> &mut [i32] {
        Arc::make_mut(&mut self.0[h]).as_mut_slice()
    }

    /// Sum of the 24 hourly rows of day `d`, Q16.16 mm over all points.
    fn day_total(&self, d: usize) -> i64 {
        self.0[d * 24..(d + 1) * 24].iter().map(|row| row.iter().map(|v| i64::from(*v)).sum::<i64>()).sum()
    }
}

/// Source of the robustness factors (1 + ε ξ): normals from substream 16 + j by Box–Muller pairs,
/// one per generated cell in generation order, truncated at ±3 (TDD §7).
#[derive(Clone)]
struct Factors {
    stream: Prng,
    spare: Option<Fx64>,
    eps: Fx64,
}

impl Factors {
    fn next(&mut self) -> Fx64 {
        let xi = if let Some(b) = self.spare.take() {
            b
        } else {
            let (a, b) = self.stream.standard_normal_pair();
            self.spare = Some(b);
            a
        };
        Fx64::ONE.add(self.eps.mul(Fx64::clamp(xi, XI_CLIP.neg(), XI_CLIP)))
    }
}

/// Counters of the generation phase.
#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    storms: [u32; 2],
    cells: u32,
    capped: u32,
}

/// A rain cell: centre and radius (km), active interval [t_s, t_e) (h), intensity (mm h⁻¹).
#[derive(Debug, Clone, Copy)]
struct Cell {
    x: Fx64,
    y: Fx64,
    r: Fx64,
    ts: Fx64,
    te: Fx64,
    intensity: Fx64,
}

/// State of the generation phase.
#[derive(Clone)]
struct Generation {
    factors: Option<Factors>,
    budget: StepBudget,
    bins: Bins,
    counts: Counts,
}

/// Adds one cell to the bins: depth = intensity × overlap of [t_s, t_e) with each observed hour, at
/// every grid point covered by both the cell disc and the storm disc (distances ≤ radii).
fn rasterise(bins: &mut Bins, storm: &Storm, cell: &Cell) {
    let Cell { x: cx, y: cy, r: rc, ts, te, intensity } = *cell;
    let end = Fx64::from_int(i32::try_from(HOURS).unwrap_or(0));
    if te <= Fx64::ZERO || ts >= end {
        return;
    }
    // Hours touched: at most 8 (lifetimes stay below 5.3 h).
    let first = ts.floor_int().max(0);
    let last_excl = (te.floor_int() + i64::from(te.fract() > Fx64::ZERO)).min(i64::try_from(HOURS).unwrap_or(0));
    let mut depths = [(0usize, 0i32); 8];
    let mut n = 0usize;
    let mut h = first;
    while h < last_excl && n < depths.len() {
        let hs = Fx64::from_int(i32::try_from(h).unwrap_or(0));
        let overlap = te.min(hs.add(Fx64::ONE)).sub(ts.max(hs));
        if overlap > Fx64::ZERO {
            let d = i32::try_from(intensity.mul(overlap).raw() >> 16).unwrap_or(i32::MAX);
            if d > 0 {
                depths[n] = (usize::try_from(h).unwrap_or(0), d);
                n += 1;
            }
        }
        h += 1;
    }
    if n == 0 {
        return;
    }
    let (rc2, rs2) = (square(rc), square(storm.r));
    // Index range of points within rc of the centre: 2i + 1 ∈ [c − rc, c + rc].
    let range = |c: Fx64| -> (usize, usize) {
        let lo = c.sub(rc).sub(Fx64::ONE).floor_int().div_euclid(2);
        let hi = c.add(rc).sub(Fx64::ONE).floor_int().div_euclid(2) + 1;
        let max = i64::try_from(NG).unwrap_or(0) - 1;
        (usize::try_from(lo.clamp(0, max)).unwrap_or(0), usize::try_from(hi.clamp(-1, max)).unwrap_or(0))
    };
    let (ix0, ix1) = range(cx);
    let (iy0, iy1) = range(cy);
    if c_outside(cx, rc) || c_outside(cy, rc) {
        return;
    }
    let mut covered: Vec<usize> = Vec::new();
    for iy in iy0..=iy1 {
        let py = grid_coord(iy);
        let (dyc, dys) = (square(py.sub(cy)), square(py.sub(storm.y)));
        for ix in ix0..=ix1 {
            let px = grid_coord(ix);
            if dyc.add(square(px.sub(cx))) > rc2 || dys.add(square(px.sub(storm.x))) > rs2 {
                continue;
            }
            covered.push(iy * NG + ix);
        }
    }
    for &(h, d) in &depths[..n] {
        let row = bins.row_mut(h);
        for &p in &covered {
            row[p] = row[p].saturating_add(d);
        }
    }
}

/// True when a cell centred at c with radius rc cannot reach any grid coordinate in [1, 63].
fn c_outside(c: Fx64, rc: Fx64) -> bool {
    c.add(rc) < Fx64::ONE || c.sub(rc) > Fx64::from_int(SIDE_KM - 1)
}

/// The cells of one storm (TDD §4): a Poisson process of density ζ_c on the part of the cell
/// domain [−b_c, L + b_c]² inside the storm disc's bounding square, by ordered x-spacings
/// Exp(ζ_c × height) and uniform y; per cell x, y, radius, lag, lifetime, intensity.
fn cells(seed: &[u8; 32], ty: usize, index: usize, storm: &Storm, gen_state: &mut Generation) -> Result<(), SimError> {
    let (dlo, dhi) = (Fx64::from_int(-CELL_BUFFER_KM), Fx64::from_int(SIDE_KM + CELL_BUFFER_KM));
    let (x0, x1) = (storm.x.sub(storm.r).max(dlo), storm.x.add(storm.r).min(dhi));
    let (y0, y1) = (storm.y.sub(storm.r).max(dlo), storm.y.add(storm.r).min(dhi));
    if x0 >= x1 || y0 >= y1 {
        return Ok(());
    }
    let (width, height) = (x1.sub(x0), y1.sub(y0));
    let rate_x = ZETA_C.mul(height);
    if rate_x <= Fx64::ZERO {
        return Ok(());
    }
    // Cap: mean + 10 standard deviations of the Poisson count, ⌈μ + 10 √μ⌉ (O-6).
    let mu = rate_x.mul(width);
    let bound = mu.add(sqrt(mu).mul_int(10));
    let cap = bound.floor_int() + i64::from(bound.fract() > Fx64::ZERO);
    let cap = usize::try_from(cap).unwrap_or(0);
    let mut src = Prng::substream(seed, CELL_STREAM[ty] + index as u64);
    let mut x = x0;
    let mut generated = 0usize;
    loop {
        x = x.add(unit_exponential(&mut src).div(rate_x));
        if x >= x1 {
            return Ok(());
        }
        if generated == cap {
            gen_state.counts.capped += 1;
            return Ok(());
        }
        gen_state.budget.charge()?;
        let y = y0.add(height.mul(src.unit_closed_open()));
        let r = INV_PHI_C.mul(unit_exponential(&mut src));
        let lag = INV_BETA[ty].mul(unit_exponential(&mut src));
        let life = INV_ETA[ty].mul(unit_exponential(&mut src));
        let mut intensity = THETA.mul(unit_exponential(&mut src));
        if let Some(f) = gen_state.factors.as_mut() {
            intensity = intensity.mul(f.next());
        }
        generated += 1;
        gen_state.counts.cells += 1;
        let ts = storm.t.add(lag);
        rasterise(&mut gen_state.bins, storm, &Cell { x, y, r, ts, te: ts.add(life), intensity });
    }
}

/// The standard normals of the temperature series of one seed, in order (substream 0, Box–Muller
/// pairs: the first of a pair, then its spare).
fn xi_series(seed: &[u8; 32]) -> Vec<Fx64> {
    let mut src = Prng::substream(seed, 0);
    let total = TEMP_SPIN_UP_DAYS + DAYS;
    let mut out = Vec::with_capacity(total);
    let mut spare: Option<Fx64> = None;
    for _ in 0..total {
        out.push(if let Some(b) = spare.take() {
            b
        } else {
            let (x, y) = src.standard_normal_pair();
            spare = Some(y);
            x
        });
    }
    out
}

/// Daily Tmax of the observed days (TDD §2.3), with R_t the domain-mean daily rain (mm), from the
/// normals `xi` of the AR(4) noise.
fn tmax_series_from(xi: &[Fx64], daily_rain: &[Fx64; DAYS]) -> [Fx64; DAYS] {
    let total = TEMP_SPIN_UP_DAYS + DAYS;
    let mut a = [Fx64::ZERO; 4]; // a_{t−1} … a_{t−4}
    let mut out = [Fx64::ZERO; DAYS];
    for (k, xi_k) in xi.iter().enumerate().take(total) {
        let mut next = SD_W.mul(*xi_k);
        for (c, prev) in AR.iter().zip(a.iter()) {
            next = next.add(c.mul(*prev));
        }
        a = [next, a[0], a[1], a[2]];
        if k >= TEMP_SPIN_UP_DAYS {
            let d = k - TEMP_SPIN_UP_DAYS;
            let z = seasonal(FIRST_DAY_OF_YEAR + i64::try_from(d).unwrap_or(0)).add(next);
            out[d] = TMAX_0.add(TMAX_PC1.mul(z)).add(TMAX_RAIN.mul(daily_rain[d]));
        }
    }
    out
}

/// Deterministic part of PC1 on day of year t: 2.1 sin(2πt/365) + 4.7 cos(2πt/365).
fn seasonal(t: i64) -> Fx64 {
    let angle = ANGLE_PER_DAY.mul_int(t);
    SEAS_SIN.mul(sin(angle)).add(SEAS_COS.mul(cos(angle)))
}

/// T̄: the deterministic mean Tmax of July (z_t without a_t, no rain term, averaged over the month).
#[must_use]
pub fn t_bar() -> Fx64 {
    let mut sum = Fx64::ZERO;
    for t in FIRST_DAY_OF_YEAR..FIRST_DAY_OF_YEAR + JULY_DAYS {
        sum = sum.add(seasonal(t));
    }
    TMAX_0.add(TMAX_PC1.mul(sum.div_int(JULY_DAYS)))
}

/// Everything an attempt yields, before the descriptor is normalised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunStats {
    /// S, Q32.32 mm.
    pub s: i64,
    /// Largest hourly depth at p* within the window of S, Q32.32 mm.
    pub peak_hour: i64,
    /// Tmax on the day of h* minus T̄, Q32.32 °C.
    pub tmax_anomaly: i64,
    /// Storms generated per type.
    pub storms: [u32; 2],
    /// Cells generated.
    pub cells: u32,
    /// Truncations by a cap (storm lists and cell lists).
    pub capped: u32,
    /// Total observed rain over all grid points, Q16.16 mm.
    pub rain_total: i64,
    /// Mean of the observed daily Tmax, Q32.32 °C.
    pub tmax_mean: i64,
}

/// Peak position of S.
#[derive(Debug, Clone, Copy)]
struct Peak {
    s: i64, // Q16.16 mm
    p: usize,
    h: usize,
}

fn checkpoint(h: usize, s: i64, tmax: Fx64, storms_so_far: u32, sums: &[i64]) -> Result<Checkpoint, SimError> {
    let mut w = CheckpointWriter::new();
    w.u32(u32::try_from(h).unwrap_or(u32::MAX)).i64(s << 16).fx32(tmax.to_fx32()).u32(storms_so_far);
    for by in 0..BLOCKS {
        for bx in 0..BLOCKS {
            let mut m = 0i64;
            for iy in 4 * by..4 * by + 4 {
                for ix in 4 * bx..4 * bx + 4 {
                    m = m.max(sums[iy * NG + ix]);
                }
            }
            // Q16.16 mm → 0.1 mm, floor, saturating.
            w.u16(u16::try_from(((m * 10) >> 16).clamp(0, i64::from(u16::MAX))).unwrap_or(u16::MAX));
        }
    }
    w.finish()
}

/// One planned storm: where it came from (which seed's lists), its type and its index there (the
/// cell substream is `CELL_STREAM[ty] + index` of that seed).
#[derive(Clone, Copy)]
struct Plan {
    storm: Storm,
    ty: usize,
    index: usize,
    seed: usize,
}

/// The **complete state** of an attempt after `hour` of the observed hours (AI plan, stage 1: a
/// state that can be cloned and resumed with fresh randomness by the rare-event algorithm). It holds
/// the storms and cells of the month (already realised), the hourly rain bins, the daily
/// temperature, the sweep (sliding sums, the peak so far) and the seeds that produced them.
/// Private-platform code, not consensus; no TDD value changes.
///
/// - `advance_to` and `finish` are the attempt itself: `simulate` is `State::new` then `finish`, so a
///   run cut anywhere and continued from a clone is bit-identical to the uninterrupted run.
/// - `resume` gives a clone fresh randomness for the future only: the storms that have not yet
///   started (a Poisson process is memoryless, so the storms of a fresh seed from the current hour on
///   are a valid future) with their cells, and the daily temperature noise from the next day on. The
///   storms already started, their cells and everything swept stay. It is not offered for a robustness
///   variant (the intensity factors are drawn in one sequence over all cells).
#[derive(Clone)]
pub struct State {
    seeds: Vec<[u8; 32]>,
    plan: Vec<Plan>,
    /// (first noise index, seed id), ascending; the first entry is (0, 0).
    noise: Vec<(usize, usize)>,
    variant: Option<u16>,
    eps: Fx64,
    capped_lists: u32,
    bins: Bins,
    counts: Counts,
    tmax: [Fx64; DAYS],
    rain_total: i64,
    origins: Vec<Fx64>,
    hour: usize,
    sums: Vec<i64>,
    peak: Peak,
    started: usize,
}

/// The rain bins and counters of a plan.
fn generate(seeds: &[[u8; 32]], plan: &[Plan], variant: Option<u16>, eps: Fx64) -> Result<(Bins, Counts), SimError> {
    let mut g = Generation {
        factors: variant.map(|j| Factors { stream: Prng::substream(&seeds[0], 16 + u64::from(j)), spare: None, eps }),
        budget: StepBudget::new(CELL_BUDGET),
        bins: Bins::new(),
        counts: Counts { storms: [0, 0], cells: 0, capped: 0 },
    };
    for p in plan {
        g.counts.storms[p.ty] += 1;
        cells(&seeds[p.seed], p.ty, p.index, &p.storm, &mut g)?;
    }
    Ok((g.bins, g.counts))
}

/// Daily domain-mean rain (Q32.32 mm) and the total observed rain (Q16.16 mm) of some bins.
fn daily_rain(bins: &Bins) -> ([Fx64; DAYS], i64) {
    let mut daily = [Fx64::ZERO; DAYS];
    let mut rain_total = 0i64;
    for (d, slot) in daily.iter_mut().enumerate() {
        let total: i64 = bins.day_total(d);
        rain_total += total;
        // Q16.16 total / 1,024 points = Q32.32 × 2^16 / 2^10.
        *slot = Fx64::from_raw(total << 6);
    }
    (daily, rain_total)
}

/// The noise normals of the series: segment by segment from the seeds named.
fn noise_normals(seeds: &[[u8; 32]], noise: &[(usize, usize)]) -> Vec<Fx64> {
    let total = TEMP_SPIN_UP_DAYS + DAYS;
    let series: Vec<Vec<Fx64>> = seeds.iter().map(xi_series).collect();
    (0..total)
        .map(|k| {
            let id = noise.iter().rev().find(|(first, _)| *first <= k).map_or(0, |(_, id)| *id);
            series[id][k]
        })
        .collect()
}

impl State {
    /// The state at hour 0 of the attempt of `seed` (robustness variant `variant` with size `eps`).
    pub fn new(seed: &[u8; 32], variant: Option<u16>, eps: Fx64) -> Result<State, SimError> {
        // Phase 1: storms of both types, then their cells, type 1 first (generation order).
        let (s1, c1) = storms(seed, 0);
        let (s2, c2) = storms(seed, 1);
        let mut plan = Vec::with_capacity(s1.len() + s2.len());
        for (ty, list) in [(0usize, &s1), (1, &s2)] {
            for (index, storm) in list.iter().enumerate() {
                plan.push(Plan { storm: *storm, ty, index, seed: 0 });
            }
        }
        let seeds = alloc::vec![*seed];
        let (bins, mut counts) = generate(&seeds, &plan, variant, eps)?;
        counts.capped += u32::from(c1) + u32::from(c2);
        Ok(State::assemble(seeds, plan, alloc::vec![(0, 0)], variant, eps, u32::from(c1) + u32::from(c2), bins, counts))
    }

    #[allow(clippy::too_many_arguments, reason = "the pieces of one state, built in one place")]
    fn assemble(
        seeds: Vec<[u8; 32]>,
        plan: Vec<Plan>,
        noise: Vec<(usize, usize)>,
        variant: Option<u16>,
        eps: Fx64,
        capped_lists: u32,
        bins: Bins,
        counts: Counts,
    ) -> State {
        // Daily domain-mean rain and Tmax.
        let (daily, rain_total) = daily_rain(&bins);
        let tmax = tmax_series_from(&noise_normals(&seeds, &noise), &daily);
        // Storm origins of both types, merged in time order, for the checkpoint counters.
        let mut origins: Vec<Fx64> = plan.iter().map(|p| p.storm.t).collect();
        origins.sort_unstable();
        State {
            seeds,
            plan,
            noise,
            variant,
            eps,
            capped_lists,
            bins,
            counts,
            tmax,
            rain_total,
            origins,
            hour: 0,
            sums: vec![0i64; POINTS],
            peak: Peak { s: i64::MIN, p: 0, h: FIRST_OBSERVED },
            started: 0,
        }
    }

    /// Hours swept so far (of 768).
    #[must_use]
    pub fn hour(&self) -> usize {
        self.hour
    }

    /// The largest 24-hour depth at any point so far, mm (S so far), Q32.32.
    #[must_use]
    pub fn running_s(&self) -> Fx64 {
        if self.hour > FIRST_OBSERVED { Fx64::from_raw(self.peak.s << 16) } else { Fx64::ZERO }
    }

    /// A copy whose future is drawn from `fresh` (see the type's documentation).
    pub fn resume(&self, fresh: &[u8; 32]) -> Result<State, SimError> {
        if self.variant.is_some() {
            return Err(SimError::Unsupported);
        }
        let now = Fx64::from_int(i32::try_from(self.hour).unwrap_or(0));
        let mut seeds = self.seeds.clone();
        seeds.push(*fresh);
        let id = seeds.len() - 1;
        let mut plan: Vec<Plan> = self.plan.iter().filter(|p| p.storm.t < now).copied().collect();
        let (s1, c1) = storms(fresh, 0);
        let (s2, c2) = storms(fresh, 1);
        for (ty, list) in [(0usize, &s1), (1, &s2)] {
            for (index, storm) in list.iter().enumerate() {
                if storm.t >= now {
                    plan.push(Plan { storm: *storm, ty, index, seed: id });
                }
            }
        }
        // Noise: the current day and the days before keep their normals.
        let first_new = TEMP_SPIN_UP_DAYS + self.hour / 24 + 1;
        let mut noise: Vec<(usize, usize)> =
            self.noise.iter().filter(|(first, _)| *first < first_new).copied().collect();
        noise.push((first_new, id));
        let (bins, mut counts) = generate(&seeds, &plan, None, self.eps)?;
        let capped = self.capped_lists + u32::from(c1) + u32::from(c2);
        counts.capped += capped;
        let mut next = State::assemble(seeds, plan, noise, None, self.eps, capped, bins, counts);
        next.hour = self.hour;
        next.sums.clone_from(&self.sums);
        next.peak = self.peak;
        next.started = self.started;
        Ok(next)
    }

    /// Sweeps the hours up to `until` (at most 768), writing the checkpoints of TDD §3 into `out`
    /// and the steps into `sink`.
    pub fn advance_with(
        &mut self,
        until: usize,
        mut out: Option<&mut Outcome<CHECKPOINTS>>,
        sink: &mut dyn TraceSink,
    ) -> Result<(), SimError> {
        for h in self.hour..until.min(HOURS) {
            for (p, sum) in self.sums.iter_mut().enumerate() {
                *sum += i64::from(self.bins.get(h, p));
                if h >= WINDOW {
                    *sum -= i64::from(self.bins.get(h - WINDOW, p));
                }
                if h >= FIRST_OBSERVED && *sum > self.peak.s {
                    self.peak = Peak { s: *sum, p, h };
                }
            }
            let running = if h >= FIRST_OBSERVED { self.peak.s } else { 0 };
            let end_of_hour = Fx64::from_int(i32::try_from(h + 1).unwrap_or(0));
            while self.started < self.origins.len() && self.origins[self.started] < end_of_hour {
                self.started += 1;
            }
            let day_tmax = self.tmax[h / 24];
            let domain_mean = Fx64::from_raw((self.sums.iter().sum::<i64>()) << 6);
            sink.step(u32::try_from(h).unwrap_or(u32::MAX), &[Fx64::from_raw(running << 16), day_tmax, domain_mean]);
            if (h + 1) % CHECKPOINT_EVERY == 0
                && let Some(o) = out.as_deref_mut()
            {
                o.checkpoints[(h + 1) / CHECKPOINT_EVERY - 1] =
                    checkpoint(h, running, day_tmax, u32::try_from(self.started).unwrap_or(u32::MAX), &self.sums)?;
            }
            self.hour = h + 1;
        }
        Ok(())
    }

    /// Sweeps up to `until` without a trace.
    pub fn advance_to(&mut self, until: usize, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        self.advance_with(until, Some(out), &mut NoTrace)
    }

    /// Sweeps up to `until` without writing checkpoints (the amplification algorithms step hour by hour).
    pub fn advance_quiet(&mut self, until: usize) -> Result<(), SimError> {
        self.advance_with(until, None, &mut NoTrace)
    }

    /// The seed that drives the future of this state (the attempt's own seed, or the fresh seed of the last `resume`).
    #[must_use]
    pub fn future_seed(&self) -> &[u8; 32] {
        self.seeds.last().unwrap_or(&self.seeds[0])
    }

    /// Sweeps to the end and returns the statistics, filling `out`.
    pub fn finish_with(
        mut self,
        out: &mut Outcome<CHECKPOINTS>,
        sink: &mut dyn TraceSink,
    ) -> Result<RunStats, SimError> {
        self.advance_with(HOURS, Some(&mut *out), sink)?;
        let (bins, peak, tmax) = (&self.bins, self.peak, &self.tmax);
        // Descriptor inputs at (p*, h*).
        let window = peak.h + 1 - WINDOW..=peak.h;
        let wet_hours = window.clone().filter(|h| bins.get(*h, peak.p) > 0).count();
        let peak_hour = window.clone().map(|h| bins.get(h, peak.p)).max().unwrap_or(0);
        let over = (0..POINTS)
            .filter(|p| window.clone().map(|h| i64::from(bins.get(h, *p))).sum::<i64>() >= AREA_THRESHOLD_MM << 16)
            .count();
        let tmax_anomaly = tmax[peak.h / 24].sub(t_bar());
        let tmax_mean = tmax.iter().fold(Fx64::ZERO, |a, t| a.add(*t)).div_int(i64::try_from(DAYS).unwrap_or(1));

        let s = Fx64::from_raw(peak.s << 16);
        let peak_hour = Fx64::from_raw(i64::from(peak_hour) << 16);
        out.extreme_s = s;
        out.descriptor = descriptor(s, over, wet_hours, peak.p, peak.h, peak_hour, tmax_anomaly);
        Ok(RunStats {
            s: s.raw(),
            peak_hour: peak_hour.raw(),
            tmax_anomaly: tmax_anomaly.raw(),
            storms: self.counts.storms,
            cells: self.counts.cells,
            capped: self.counts.capped,
            rain_total: self.rain_total,
            tmax_mean: tmax_mean.raw(),
        })
    }

    /// Sweeps to the end and returns the statistics, filling `out`.
    pub fn finish(self, out: &mut Outcome<CHECKPOINTS>) -> Result<RunStats, SimError> {
        self.finish_with(out, &mut NoTrace)
    }
}

/// The **Markov chain of S** for the rare-event algorithms (AI plan, stage 1): the same process as
/// [`State`] with the storms generated **lazily**, at the hour they start, instead of the whole month
/// at once. A state at hour h then holds exactly what the future depends on: the cells of the storms
/// already started (in the hourly bins), the sliding sums, the peak, and the storms not yet started
/// (their origins, positions and radii). Cloning it and redrawing the not-yet-started storms from a
/// fresh seed (`resume`) is the table's own law from that state, and costs a copy of the bins instead
/// of a month of generation (measured: 12 ms for a month, against microseconds per hour).
///
/// It yields S and nothing else: no temperature, checkpoints or descriptor (those need the whole
/// month's rain and stay with [`State`]). A chain stepped through the 768 hours gives exactly the S
/// of the attempt (tested): the bins of an hour are complete once every storm that starts before the
/// end of that hour is generated, and the sums only read bins up to that hour.
#[derive(Clone)]
pub struct Chain {
    seeds: Vec<[u8; 32]>,
    /// Storms not yet generated, ascending by origin; `pending[next..]` are still to come.
    pending: Vec<Plan>,
    next: usize,
    generation: Generation,
    hour: usize,
    sums: Vec<i64>,
    peak: Peak,
}

impl Chain {
    /// The chain at hour 0 of the attempt of `seed`.
    #[must_use]
    pub fn new(seed: &[u8; 32]) -> Chain {
        let mut c = Chain {
            seeds: alloc::vec![*seed],
            pending: Vec::new(),
            next: 0,
            generation: Generation {
                factors: None,
                budget: StepBudget::new(CELL_BUDGET),
                bins: Bins::new(),
                counts: Counts::default(),
            },
            hour: 0,
            sums: vec![0i64; POINTS],
            peak: Peak { s: i64::MIN, p: 0, h: FIRST_OBSERVED },
        };
        c.pending = Chain::future_storms(seed, 0, Fx64::from_int(-SPIN_UP_HOURS));
        c
    }

    /// The storms of `seed` that start at or after `from`, ascending by origin, with the id of the seed.
    fn future_storms(seed: &[u8; 32], id: usize, from: Fx64) -> Vec<Plan> {
        let mut out = Vec::new();
        for ty in 0..2usize {
            let (list, _) = storms(seed, ty);
            for (index, storm) in list.into_iter().enumerate() {
                if storm.t >= from {
                    out.push(Plan { storm, ty, index, seed: id });
                }
            }
        }
        out.sort_by_key(|p| p.storm.t);
        out
    }

    /// Hours swept so far (of 768).
    #[must_use]
    pub fn hour(&self) -> usize {
        self.hour
    }

    /// Whether the 768 hours are done.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.hour >= HOURS
    }

    /// The largest 24-hour depth at any point so far, Q32.32 (zero before the first observed hour).
    #[must_use]
    pub fn running_s(&self) -> Fx64 {
        if self.hour > FIRST_OBSERVED { Fx64::from_raw(self.peak.s << 16) } else { Fx64::ZERO }
    }

    /// Whether S is observed yet (24 hours swept).
    #[must_use]
    pub fn observed(&self) -> bool {
        self.hour > FIRST_OBSERVED
    }

    /// The largest current 24-hour depth over the points, Q32.32 (a feature of the state).
    #[must_use]
    pub fn window_max(&self) -> Fx64 {
        Fx64::from_raw(self.sums.iter().copied().max().unwrap_or(0) << 16)
    }

    /// Storms started so far, per type.
    #[must_use]
    pub fn started_storms(&self) -> [u32; 2] {
        self.generation.counts.storms
    }

    /// The hour of the peak so far (0 before the first observed hour).
    #[must_use]
    pub fn peak_hour(&self) -> usize {
        if self.observed() { self.peak.h } else { 0 }
    }

    /// The seed that drives the storms still to come.
    #[must_use]
    pub fn future_seed(&self) -> &[u8; 32] {
        self.seeds.last().unwrap_or(&self.seeds[0])
    }

    /// Sweeps one hour: generates the storms that start before its end, then updates the sums.
    pub fn step(&mut self) -> Result<(), SimError> {
        let h = self.hour;
        if h >= HOURS {
            return Err(SimError::BudgetExceeded);
        }
        let end_of_hour = Fx64::from_int(i32::try_from(h + 1).unwrap_or(0));
        while self.next < self.pending.len() && self.pending[self.next].storm.t < end_of_hour {
            let p = self.pending[self.next];
            self.next += 1;
            self.generation.counts.storms[p.ty] += 1;
            cells(&self.seeds[p.seed], p.ty, p.index, &p.storm, &mut self.generation)?;
        }
        for (p, sum) in self.sums.iter_mut().enumerate() {
            *sum += i64::from(self.generation.bins.get(h, p));
            if h >= WINDOW {
                *sum -= i64::from(self.generation.bins.get(h - WINDOW, p));
            }
            if h >= FIRST_OBSERVED && *sum > self.peak.s {
                self.peak = Peak { s: *sum, p, h };
            }
        }
        self.hour = h + 1;
        Ok(())
    }

    /// A copy whose future (the storms not yet started) is drawn from `fresh`; the past, the cells
    /// of the storms already started and the sums stay.
    #[must_use]
    pub fn resume(&self, fresh: &[u8; 32]) -> Chain {
        let mut next = self.clone();
        next.seeds.push(*fresh);
        let id = next.seeds.len() - 1;
        let now = Fx64::from_int(i32::try_from(self.hour).unwrap_or(0));
        next.pending = Chain::future_storms(fresh, id, now);
        next.next = 0;
        next
    }

    /// The per-hour totals of the rain of the storms already started over the next `ahead` hours at
    /// their worst point: the committed part of the future (a feature of the complete state).
    #[must_use]
    pub fn committed_peak_ahead(&self, ahead: usize) -> Fx64 {
        let h = self.hour;
        let end = (h + ahead).min(HOURS);
        let mut best = 0i64;
        for p in 0..POINTS {
            let mut run: i64 = (h.saturating_sub(WINDOW)..h).map(|k| i64::from(self.generation.bins.get(k, p))).sum();
            for k in h..end {
                run += i64::from(self.generation.bins.get(k, p));
                if k >= WINDOW {
                    run -= i64::from(self.generation.bins.get(k - WINDOW, p));
                }
                best = best.max(run);
            }
        }
        Fx64::from_raw(best << 16)
    }
}

/// The whole attempt; `variant` selects robustness variant j (1 to 8) with ε = [`EPS_ROBUST`].
fn simulate(
    seed: &[u8; 32],
    variant: Option<u16>,
    out: &mut Outcome<CHECKPOINTS>,
    sink: &mut dyn TraceSink,
) -> Result<RunStats, SimError> {
    simulate_eps(seed, variant, EPS_ROBUST, out, sink)
}

/// The whole attempt with robustness size `eps`.
fn simulate_eps(
    seed: &[u8; 32],
    variant: Option<u16>,
    eps: Fx64,
    out: &mut Outcome<CHECKPOINTS>,
    sink: &mut dyn TraceSink,
) -> Result<RunStats, SimError> {
    State::new(seed, variant, eps)?.finish_with(out, sink)
}

fn ratio(n: usize, d: usize) -> Fx64 {
    Fx64::from_ratio(i64::try_from(n).unwrap_or(0), i64::try_from(d).unwrap_or(1))
}

/// The eight dimensions of TDD §6.
fn descriptor(
    s: Fx64,
    over: usize,
    wet_hours: usize,
    p: usize,
    h: usize,
    peak_hour: Fx64,
    tmax_anomaly: Fx64,
) -> [Fx32; swanomaly_primitives::params::DESCRIPTOR_MAX] {
    use calibration::{MU_R, MU_S, S_R, S_S, S_T};
    let (ix, iy) = (p % NG, p / NG);
    // 2 x / L − 1 with x = 2i + 1: (4i + 2 − 64) / 64.
    let loc = |i: usize| Fx64::from_ratio(i64::try_from(4 * i + 2).unwrap_or(0) - 64, 64);
    let mut d = [Fx32::ZERO; swanomaly_primitives::params::DESCRIPTOR_MAX];
    d[0] = swanomaly_engines::magnitude(s, MU_S, S_S);
    d[1] = ratio(over, POINTS).to_fx32();
    d[2] = ratio(wet_hours, WINDOW).to_fx32();
    d[3] = loc(ix).to_fx32();
    d[4] = loc(iy).to_fx32();
    d[5] = ratio(h - FIRST_OBSERVED, HOURS - WINDOW).to_fx32();
    d[6] = tanh(peak_hour.sub(MU_R).div(S_R.mul_int(4))).to_fx32();
    d[7] = tanh(tmax_anomaly.div(S_T.mul_int(4))).to_fx32();
    d
}

/// The ATM-03 v2 reference simulator (the v1 simulator, ADR 0163).
#[derive(Debug, Clone, Copy, Default)]
pub struct Atm03;

impl Simulator<CHECKPOINTS> for Atm03 {
    const TABLE_ID: u32 = 1003;
    const VERSION: u32 = 2;
    const DESCRIPTOR_LEN: usize = 8;
    /// The rain process is the forcing (TDD §7, founder decision 2).
    const DYNAMICS: Dynamics = Dynamics::NoiseDriven;

    fn run(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        simulate(seed, None, out, &mut NoTrace).map(|_| ())
    }

    fn run_traced(seed: &[u8; 32], out: &mut Outcome<CHECKPOINTS>, sink: &mut dyn TraceSink) -> Result<(), SimError> {
        simulate(seed, None, out, sink).map(|_| ())
    }

    /// TDD §7: the seed is kept and every cell intensity is multiplied by (1 + ε ξ), ξ a standard
    /// normal from substream 16 + k truncated at ±3, ε = [`EPS_ROBUST`].
    fn run_perturbed(seed: &[u8; 32], k: u16, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        if !(1..=8).contains(&k) {
            return Err(SimError::Unsupported);
        }
        simulate(seed, Some(k), out, &mut NoTrace).map(|_| ())
    }
}

/// Research only (choice of ε by the persistence check of the batch decision sheets): robustness
/// variant `k` with the intensity factor (1 + `eps` ξ). Never used by mining, verification or the
/// Validation Lab; with [`EPS_ROBUST`] it gives `run_perturbed`.
pub fn run_perturbed_with(seed: &[u8; 32], k: u16, eps: Fx64, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
    if !(1..=8).contains(&k) {
        return Err(SimError::Unsupported);
    }
    simulate_eps(seed, Some(k), eps, out, &mut NoTrace).map(|_| ())
}

/// Runs an attempt and returns its calibration statistics (private platform only).
pub fn run_stats(seed: &[u8; 32]) -> Result<RunStats, SimError> {
    let mut out = Outcome::<CHECKPOINTS>::default();
    simulate(seed, None, &mut out, &mut NoTrace)
}

#[cfg(test)]
mod tests;
