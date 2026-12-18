//! Fibre-bundle load-redistribution engine (item M3 of batch 12: one engine for MAT-03, MAT-09 and
//! IND-04) with three load-sharing rules:
//!
//! - [`ElsBundle`]: **equal load sharing** under quasi-static driving (MAT-03 §2.2, Pradhan et al.
//!   2010, Sec. III): with thresholds sorted x_(1) ≤ … ≤ x_(N), the load that breaks the k-th
//!   weakest fibre is F_k = (N − k + 1) x_(k); a burst starts at a load record and runs to the next
//!   record minus one; after the global maximum the rest fails in one final burst. Streaming: the
//!   table pushes thresholds in sorted order and checkpoints as it goes. Also the global load
//!   sharing check of IND-04 (bundle strength max F_k / N).
//! - [`LlsRing`]: **local load sharing on a ring** (MAT-09 §2.2, Kloster et al. 1997, Sec. III): an
//!   intact element with n_l and n_r broken neighbours on its left and right carries
//!   x (2 + n_l + n_r); the element with the smallest t_i / (2 + m_i) fails next; failures at fixed
//!   x form a burst; x rises only when no intact element is overloaded. Exactly N steps.
//! - [`GridLls`]: **local load sharing on a square lattice with parallel generations** (IND-04 §2,
//!   Hidalgo et al. 2002, Eqs. 2–3 in the γ → ∞ limit): every overloaded cell fails in the same
//!   generation and its load goes, in equal parts, to the intact cells at the smallest Euclidean
//!   distance; the ring of abutment cells around the panel has infinite strength and absorbs what
//!   it receives.
//!
//! Integer and fixed-point only: thresholds in Q0.32 or Q32.32, ELS loads in `i128`, LLS keys
//! compared by exact cross-multiplication (no division in the comparison, MAT-09 §3), lattice loads
//! in `i64`. Ties go to the lowest index. Every threshold law and size is an input.

use alloc::vec;
use alloc::vec::Vec;

use swanomaly_fixmath::Fx64;

use crate::EngineError;
use crate::uniform::{UniformSource, unit_exponential};

/// N uniform order statistics on [0, 1] in increasing order by the Rényi representation (MAT-03
/// §3): x_(k) = E_k / E_{N+1}, E_k the partial sums of unit exponentials. Draws N + 1 words.
pub fn sorted_uniforms<S: UniformSource + ?Sized>(n: usize, src: &mut S) -> Vec<Fx64> {
    let mut sums = Vec::with_capacity(n);
    let mut e = Fx64::ZERO;
    for _ in 0..n {
        e = e.add(unit_exponential(src));
        sums.push(e);
    }
    let total = e.add(unit_exponential(src));
    if total <= Fx64::ZERO {
        return vec![Fx64::ZERO; n];
    }
    sums.iter().map(|s| s.div(total)).collect()
}

/// A burst of the equal-load-sharing bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burst {
    /// Index k (1-based, in sorted order) of the fibre that starts the burst: a load record.
    pub start: u32,
    /// Fibres broken in the burst.
    pub size: u32,
    /// The record load (N − k + 1) x_(k) at its start, raw (threshold units × fibres).
    pub record_load: i128,
}

/// Equal-load-sharing bundle driven quasi-statically, fed thresholds in sorted order.
#[derive(Debug, Clone)]
pub struct ElsBundle {
    n: u32,
    k: u32,
    rec_load: i128,
    rec_idx: u32,
    bursts: u32,
}

impl ElsBundle {
    /// A bundle of n ≥ 1 fibres.
    pub fn new(n: u32) -> Result<ElsBundle, EngineError> {
        if n == 0 {
            return Err(EngineError::BadParameter);
        }
        Ok(ElsBundle { n, k: 0, rec_load: 0, rec_idx: 0, bursts: 0 })
    }

    /// Breaks the next weakest fibre, threshold `x_raw` ≥ 0 (non-decreasing from call to call, in
    /// any fixed-point unit; only ratios matter). Returns the burst that this fibre closes, if it
    /// starts a new record. Calls beyond N fibres are ignored.
    pub fn push(&mut self, x_raw: i64) -> Option<Burst> {
        if self.k >= self.n {
            return None;
        }
        self.k += 1;
        let load = i128::from(self.n - self.k + 1) * i128::from(x_raw);
        if self.rec_idx != 0 && load <= self.rec_load {
            return None;
        }
        let closed = (self.rec_idx != 0).then(|| Burst {
            start: self.rec_idx,
            size: self.k - self.rec_idx,
            record_load: self.rec_load,
        });
        if closed.is_some() {
            self.bursts += 1;
        }
        self.rec_load = load;
        self.rec_idx = self.k;
        closed
    }

    /// The final burst, from the global load maximum to the last fibre pushed (the catastrophic
    /// burst that MAT-03 excludes from S).
    #[must_use]
    pub fn final_burst(&self) -> Burst {
        Burst { start: self.rec_idx, size: (self.k + 1).saturating_sub(self.rec_idx), record_load: self.rec_load }
    }

    /// max_k (N − k + 1) x_(k) so far, raw: the bundle strength times N.
    #[must_use]
    pub fn max_load(&self) -> i128 {
        self.rec_load
    }

    /// Index of the current (eventually global) load maximum.
    #[must_use]
    pub fn record_index(&self) -> u32 {
        self.rec_idx
    }

    /// Fibres broken so far.
    #[must_use]
    pub fn broken(&self) -> u32 {
        self.k
    }

    /// Bursts closed so far (pre-failure bursts).
    #[must_use]
    pub fn bursts(&self) -> u32 {
        self.bursts
    }
}

/// One failure of the local-load-sharing ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LlsFailure {
    /// The element that failed.
    pub element: u32,
    /// Step, 0-based (= elements broken before this one).
    pub step: u32,
    /// True when the load parameter had to rise for this failure (a new burst starts).
    pub load_increase: bool,
    /// Load parameter x after this failure, Q32.32 floored (thresholds in Q0.32).
    pub x: Fx64,
}

/// Indexed binary min-heap of elements, ordered by an external comparison.
#[derive(Debug, Clone)]
struct IndexedHeap {
    heap: Vec<u32>,
    pos: Vec<u32>,
}

const NOT_IN_HEAP: u32 = u32::MAX;

impl IndexedHeap {
    fn new(n: usize) -> IndexedHeap {
        IndexedHeap { heap: Vec::with_capacity(n), pos: vec![NOT_IN_HEAP; n] }
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.heap.swap(a, b);
        self.pos[self.heap[a] as usize] = u32::try_from(a).unwrap_or(NOT_IN_HEAP);
        self.pos[self.heap[b] as usize] = u32::try_from(b).unwrap_or(NOT_IN_HEAP);
    }

    fn sift_up(&mut self, mut i: usize, less: &impl Fn(u32, u32) -> bool) {
        while i > 0 {
            let parent = (i - 1) / 2;
            if !less(self.heap[i], self.heap[parent]) {
                break;
            }
            self.swap(i, parent);
            i = parent;
        }
    }

    fn sift_down(&mut self, mut i: usize, less: &impl Fn(u32, u32) -> bool) {
        loop {
            let (l, r) = (2 * i + 1, 2 * i + 2);
            let mut best = i;
            if l < self.heap.len() && less(self.heap[l], self.heap[best]) {
                best = l;
            }
            if r < self.heap.len() && less(self.heap[r], self.heap[best]) {
                best = r;
            }
            if best == i {
                break;
            }
            self.swap(i, best);
            i = best;
        }
    }

    fn push(&mut self, e: u32, less: &impl Fn(u32, u32) -> bool) {
        self.pos[e as usize] = u32::try_from(self.heap.len()).unwrap_or(NOT_IN_HEAP);
        self.heap.push(e);
        self.sift_up(self.heap.len() - 1, less);
    }

    fn pop(&mut self, less: &impl Fn(u32, u32) -> bool) -> Option<u32> {
        let top = *self.heap.first()?;
        let last = self.heap.len() - 1;
        self.swap(0, last);
        self.heap.pop();
        self.pos[top as usize] = NOT_IN_HEAP;
        if !self.heap.is_empty() {
            self.sift_down(0, less);
        }
        Some(top)
    }

    /// The key of `e` decreased.
    fn decreased(&mut self, e: u32, less: &impl Fn(u32, u32) -> bool) {
        let p = self.pos[e as usize];
        if p != NOT_IN_HEAP {
            self.sift_up(p as usize, less);
        }
    }
}

/// Local-load-sharing fibre bundle on a periodic ring (Kloster et al. 1997).
#[derive(Debug, Clone)]
pub struct LlsRing {
    thresholds: Vec<u32>,
    left: Vec<u32>,
    right: Vec<u32>,
    m: Vec<u32>,
    heap: IndexedHeap,
    x_num: u64,
    x_den: u64,
    step: u32,
    bursts: u32,
    longest: (u32, u32),
}

/// Element a fails before b: t_a/(2 + m_a) < t_b/(2 + m_b), ties to the lower index.
fn lls_less(t: &[u32], m: &[u32], a: u32, b: u32) -> bool {
    let (ia, ib) = (a as usize, b as usize);
    let lhs = u128::from(t[ia]) * (2 + u128::from(m[ib]));
    let rhs = u128::from(t[ib]) * (2 + u128::from(m[ia]));
    lhs < rhs || (lhs == rhs && a < b)
}

impl LlsRing {
    /// A ring of N = `thresholds.len()` ≥ 1 elements (fewer than 2^31) with thresholds in Q0.32.
    pub fn new(thresholds: &[u32]) -> Result<LlsRing, EngineError> {
        let n = u32::try_from(thresholds.len()).map_err(|_| EngineError::BadShape)?;
        if n == 0 || n >= 1 << 31 {
            return Err(EngineError::BadShape);
        }
        let mut ring = LlsRing {
            thresholds: thresholds.to_vec(),
            left: (0..n).map(|i| (i + n - 1) % n).collect(),
            right: (0..n).map(|i| (i + 1) % n).collect(),
            m: vec![0; thresholds.len()],
            heap: IndexedHeap::new(thresholds.len()),
            x_num: 0,
            x_den: 1,
            step: 0,
            bursts: 0,
            longest: (0, 0),
        };
        let (t, m) = (&ring.thresholds, &ring.m);
        let less = |a, b| lls_less(t, m, a, b);
        for i in 0..n {
            ring.heap.push(i, &less);
        }
        Ok(ring)
    }

    fn n(&self) -> u32 {
        u32::try_from(self.thresholds.len()).unwrap_or(u32::MAX)
    }

    /// m_j = n_l + n_r from the intact neighbours; a lone survivor sees the whole broken run on
    /// both sides, so it carries x (2 + 2(N − 1)) = 2N x, the whole load.
    fn broken_neighbours(&self, j: u32) -> u32 {
        let n = u64::from(self.n());
        let (j64, l, r) = (u64::from(j), u64::from(self.left[j as usize]), u64::from(self.right[j as usize]));
        let nl = (j64 + n - l - 1) % n;
        let nr = (r + n - j64 - 1) % n;
        u32::try_from(nl + nr).unwrap_or(u32::MAX)
    }

    /// Breaks the next element, or `None` when the ring is fully broken.
    pub fn step(&mut self) -> Option<LlsFailure> {
        let (thr, nbr) = (&self.thresholds, &self.m);
        let elem = self.heap.pop(&|p, q| lls_less(thr, nbr, p, q))?;
        let (t_e, den) = (u64::from(self.thresholds[elem as usize]), 2 + u64::from(self.m[elem as usize]));
        let load_increase = u128::from(t_e) * u128::from(self.x_den) > u128::from(self.x_num) * u128::from(den);
        if load_increase {
            (self.x_num, self.x_den) = (t_e, den);
            self.bursts += 1;
        }
        let (lft, rgt) = (self.left[elem as usize], self.right[elem as usize]);
        let size = self.n();
        if lft == elem {
            self.note_run(size, 0);
        } else {
            self.right[lft as usize] = rgt;
            self.left[rgt as usize] = lft;
            let gap = if lft == rgt { size - 1 } else { (rgt + size - lft - 1) % size };
            self.note_run(gap, (lft + 1) % size);
            for nb in if lft == rgt { [lft, lft] } else { [lft, rgt] } {
                self.m[nb as usize] = self.broken_neighbours(nb);
                let (thr, nbr) = (&self.thresholds, &self.m);
                self.heap.decreased(nb, &|p, q| lls_less(thr, nbr, p, q));
            }
        }
        let failure = LlsFailure { element: elem, step: self.step, load_increase, x: self.x() };
        self.step += 1;
        Some(failure)
    }

    fn note_run(&mut self, len: u32, start: u32) {
        if len > self.longest.0 {
            self.longest = (len, start);
        }
    }

    /// Load parameter x = F / (2N), Q32.32 floored; non-decreasing, so it is also x_max.
    #[must_use]
    pub fn x(&self) -> Fx64 {
        Fx64::from_raw(i64::try_from(self.x_num / self.x_den).unwrap_or(i64::MAX))
    }

    /// x as the exact ratio (threshold Q0.32, 2 + m) of the element that set it.
    #[must_use]
    pub fn x_ratio(&self) -> (u64, u64) {
        (self.x_num, self.x_den)
    }

    /// Elements broken so far.
    #[must_use]
    pub fn broken(&self) -> u32 {
        self.step
    }

    /// Bursts started so far (one per load increase).
    #[must_use]
    pub fn bursts(&self) -> u32 {
        self.bursts
    }

    /// Longest run of consecutive broken elements so far and its first element (the earliest
    /// longest run is kept).
    #[must_use]
    pub fn longest_run(&self) -> (u32, u32) {
        self.longest
    }
}

/// One generation of the lattice bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridGeneration {
    /// Cells that failed in this generation (0: the cascade is at rest; the generation is masked).
    pub failed_now: u32,
    /// Cells failed so far.
    pub failed_total: u32,
    /// Load absorbed by the abutment so far.
    pub absorbed: i64,
}

/// Local-load-sharing lattice with parallel generations and an abutment ring (IND-04).
#[derive(Debug, Clone)]
pub struct GridLls {
    width: i32,
    height: i32,
    load: Vec<i64>,
    strength: Vec<i64>,
    failed: Vec<bool>,
    failed_total: u32,
    absorbed: i64,
}

impl GridLls {
    /// A `width` × `height` panel (row-major, cell = y · width + x) with loads and strengths.
    /// A cell fails when its load exceeds its strength.
    pub fn new(width: u16, height: u16, load: Vec<i64>, strength: Vec<i64>) -> Result<GridLls, EngineError> {
        let cells = usize::from(width) * usize::from(height);
        if cells == 0 || load.len() != cells || strength.len() != cells {
            return Err(EngineError::BadShape);
        }
        Ok(GridLls {
            width: i32::from(width),
            height: i32::from(height),
            load,
            strength,
            failed: vec![false; cells],
            failed_total: 0,
            absorbed: 0,
        })
    }

    /// Load of a cell (0 once failed).
    #[must_use]
    pub fn load(&self, cell: usize) -> i64 {
        self.load.get(cell).copied().unwrap_or(0)
    }

    /// True once the cell has failed.
    #[must_use]
    pub fn is_failed(&self, cell: usize) -> bool {
        self.failed.get(cell).copied().unwrap_or(false)
    }

    /// Load absorbed by the abutment so far.
    #[must_use]
    pub fn absorbed(&self) -> i64 {
        self.absorbed
    }

    fn cell(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.width && y < self.height)
            .then(|| usize::try_from(y * self.width + x).unwrap_or(0))
    }

    /// Receivers of a failing cell: intact cells and abutment cells at the smallest squared
    /// distance, in row-major order of their coordinates (y, then x). `None` marks an abutment cell.
    fn receivers(&self, cell: usize) -> Vec<Option<usize>> {
        let c = i32::try_from(cell).unwrap_or(0);
        let (x0, y0) = (c % self.width, c / self.width);
        let mut best = i32::MAX;
        let mut found: Vec<(i32, i32, Option<usize>)> = Vec::new();
        let max_r = self.width.max(self.height) + 1;
        for r in 1..=max_r {
            if r * r > best {
                break;
            }
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let (x, y) = (x0 + dx, y0 + dy);
                    let target = match self.cell(x, y) {
                        Some(i) if self.failed[i] => continue,
                        Some(i) => Some(i),
                        None if (-1..=self.width).contains(&x) && (-1..=self.height).contains(&y) => None,
                        None => continue,
                    };
                    let d2 = dx * dx + dy * dy;
                    if d2 < best {
                        best = d2;
                        found.clear();
                    }
                    if d2 == best {
                        found.push((y, x, target));
                    }
                }
            }
        }
        found.sort_unstable_by_key(|&(y, x, _)| (y, x));
        found.into_iter().map(|(_, _, t)| t).collect()
    }

    /// One generation: all overloaded cells fail together and their loads are shared out; the
    /// integer remainder goes one unit each to the first receivers in row-major order (engine
    /// convention, ADR 0057). Total load is conserved: interior loads plus `absorbed`.
    pub fn generation(&mut self) -> GridGeneration {
        let failing: Vec<usize> =
            (0..self.load.len()).filter(|&i| !self.failed[i] && self.load[i] > self.strength[i]).collect();
        for &i in &failing {
            self.failed[i] = true;
        }
        let mut delta = vec![0i64; self.load.len()];
        for &i in &failing {
            let receivers = self.receivers(i);
            let count = i64::try_from(receivers.len()).unwrap_or(1).max(1);
            let (share, rem) = (self.load[i].div_euclid(count), self.load[i].rem_euclid(count));
            for (k, target) in receivers.iter().enumerate() {
                let part = share + i64::from(i64::try_from(k).unwrap_or(i64::MAX) < rem);
                match target {
                    Some(t) => delta[*t] += part,
                    None => self.absorbed += part,
                }
            }
            self.load[i] = 0;
        }
        for (l, d) in self.load.iter_mut().zip(&delta) {
            *l += d;
        }
        let failed_now = u32::try_from(failing.len()).unwrap_or(u32::MAX);
        self.failed_total += failed_now;
        GridGeneration { failed_now, failed_total: self.failed_total, absorbed: self.absorbed }
    }
}

#[cfg(test)]
mod tests;
