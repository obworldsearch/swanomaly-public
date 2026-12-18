//! Engines for searches and constructions on discrete objects (batch 10 decision sheet, "shared
//! models"): the MTH tables build on them.
//!
//! - [`BitSet`]: a fixed-size bitmap (blocked points of a cap construction, used differences of a
//!   Golomb ruler or Sidon set) with a canonical little-endian byte form for checkpoint hashes.
//! - [`fisher_yates`]: the unbiased random order of the greedy-with-priority engine (MTH-02,
//!   MTH-05): Fisher–Yates with integer draws by rejection (`Prng::below`), as those TDDs ask;
//!   [`fisher_yates_from`] reshuffles only the positions from a given index on (robustness
//!   variants that keep the order up to a checkpoint).
//! - [`count_cliques`]: clique counting in a graph of at most 64 vertices stored as `u64`
//!   adjacency rows (MTH-01, and graph storage for MTH-06 and MTH-07).
//! - [`DifferenceSet`]: the difference-bitmap engine shared by Golomb rulers (MTH-04) and Sidon
//!   sets (MTH-05): admissibility of a new element and insertion, with an independent verifier
//!   [`is_sidon`] (all pairwise sums distinct).
//! - [`U256`]: the exact unsigned integers of the window scanner (MTH-08, MTH-09) with the
//!   operations the 3x + 1 map needs, overflow reported, and [`log2_units`], log₂ in 1/65,536-bit
//!   units through the normative `log2_fixed` of Appendix A applied to the top bits.
//!
//! Integers only; fixed iteration orders; no table parameter is built in (hard rule 3).

use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use swanomaly_fixmath::log2_fixed;
use swanomaly_prng::Prng;

/// A bitmap of a fixed number of bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitSet {
    words: Vec<u64>,
    bits: usize,
}

impl BitSet {
    /// An empty bitmap of `bits` bits.
    #[must_use]
    pub fn new(bits: usize) -> BitSet {
        BitSet { words: vec![0; bits.div_ceil(64)], bits }
    }

    /// Number of bits.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bits
    }

    /// True when the bitmap has no bits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bits == 0
    }

    /// Bit `i` (false beyond the end).
    #[inline]
    #[must_use]
    pub fn contains(&self, i: usize) -> bool {
        i < self.bits && self.words.get(i / 64).is_some_and(|w| (w >> (i % 64)) & 1 == 1)
    }

    /// Sets bit `i`; returns false (and changes nothing) beyond the end.
    #[inline]
    pub fn insert(&mut self, i: usize) -> bool {
        if i >= self.bits {
            return false;
        }
        match self.words.get_mut(i / 64) {
            Some(w) => {
                *w |= 1 << (i % 64);
                true
            }
            None => false,
        }
    }

    /// Clears bit `i` (nothing beyond the end).
    #[inline]
    pub fn remove(&mut self, i: usize) {
        if let Some(w) = self.words.get_mut(i / 64) {
            *w &= !(1 << (i % 64));
        }
    }

    /// Clears every bit.
    pub fn clear(&mut self) {
        self.words.fill(0);
    }

    /// Number of set bits.
    #[must_use]
    pub fn count(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// The 64-bit words, bit i at bit i mod 64 of word i / 64.
    #[must_use]
    pub fn words(&self) -> &[u64] {
        &self.words
    }

    /// Canonical bytes: ceil(bits / 8) bytes, bit i at bit i mod 8 of byte i / 8.
    #[must_use]
    pub fn to_le_bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.words.iter().flat_map(|w| w.to_le_bytes()).collect();
        out.truncate(self.bits.div_ceil(8));
        out
    }
}

/// Fisher–Yates shuffle of the whole slice: for i from len − 1 down to 1, swap i with
/// j = `below(i + 1)` (unbiased integer draw by rejection on 32-bit words).
pub fn fisher_yates<T>(items: &mut [T], prng: &mut Prng) {
    fisher_yates_from(items, 0, prng);
}

/// Fisher–Yates shuffle of `items[from..]` only (the positions before `from` keep their order).
pub fn fisher_yates_from<T>(items: &mut [T], from: usize, prng: &mut Prng) {
    let Some(tail) = items.get_mut(from..) else { return };
    for i in (1..tail.len()).rev() {
        // i + 1 ≤ len ≤ u32::MAX for every table (orders of at most a few thousand items).
        let j = prng.below(u32::try_from(i + 1).unwrap_or(u32::MAX)) as usize;
        tail.swap(i, j);
    }
}

/// Number of j-cliques inside the vertex set `cand` of a graph of at most 64 vertices, given as
/// adjacency rows (`adj[v]` bit u set when uv is an edge; no self-loops). `j = 0` gives 1 and
/// `j = 1` gives |cand|. Vertices are enumerated in increasing order, each clique once.
#[must_use]
pub fn count_cliques(adj: &[u64], cand: u64, j: u32) -> u64 {
    match j {
        0 => 1,
        1 => u64::from(cand.count_ones()),
        2 => {
            let mut rest = cand;
            let mut total = 0u64;
            while rest != 0 {
                let v = rest.trailing_zeros() as usize;
                rest &= rest - 1;
                total += u64::from((adj.get(v).copied().unwrap_or(0) & rest).count_ones());
            }
            total
        }
        _ => {
            let mut rest = cand;
            let mut total = 0u64;
            while rest != 0 {
                let v = rest.trailing_zeros() as usize;
                rest &= rest - 1;
                let next = adj.get(v).copied().unwrap_or(0) & rest;
                if next.count_ones() + 1 >= j {
                    total += count_cliques(adj, next, j - 1);
                }
            }
            total
        }
    }
}

/// A set of distinct non-negative integers with all positive pairwise differences distinct (a
/// Golomb ruler, equivalently a Sidon set), with the bitmap of the differences used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DifferenceSet {
    elements: Vec<u32>,
    used: BitSet,
    scratch: Vec<u32>,
}

impl DifferenceSet {
    /// An empty set whose elements will lie in 0 ..= `max_element`.
    #[must_use]
    pub fn new(max_element: u32) -> DifferenceSet {
        DifferenceSet { elements: Vec::new(), used: BitSet::new(max_element as usize + 1), scratch: Vec::new() }
    }

    /// The elements, in insertion order.
    #[must_use]
    pub fn elements(&self) -> &[u32] {
        &self.elements
    }

    /// Number of elements.
    #[must_use]
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// True when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Empties the set, clearing only the differences it used (O(len²), not O(range)).
    pub fn clear(&mut self) {
        for (i, &a) in self.elements.iter().enumerate() {
            for &b in &self.elements[i + 1..] {
                self.used.remove(a.abs_diff(b) as usize);
            }
        }
        self.elements.clear();
    }

    /// True when `x` can join the set: `x` is not an element, no |x − a| is a used difference,
    /// and the new differences are distinct among themselves (x is not the midpoint of two
    /// elements). `x` beyond the range is never admissible.
    pub fn admissible(&mut self, x: u32) -> bool {
        if x as usize >= self.used.len() {
            return false;
        }
        self.scratch.clear();
        for &a in &self.elements {
            let d = x.abs_diff(a);
            if d == 0 || self.used.contains(d as usize) {
                return false;
            }
            self.scratch.push(d);
        }
        // Distinct among themselves: elements are distinct, so two equal |x − a| come from
        // a < x < b with x the midpoint. At most a few dozen values: a sort is enough.
        self.scratch.sort_unstable();
        self.scratch.windows(2).all(|w| w.first() != w.get(1))
    }

    /// Adds `x` and its differences. Call only after [`Self::admissible`] returned true.
    pub fn insert(&mut self, x: u32) {
        for &a in &self.elements {
            self.used.insert(x.abs_diff(a) as usize);
        }
        self.elements.push(x);
    }
}

/// Independent verifier: true when the values are distinct and all sums a + b (a ≤ b) are
/// distinct (Sidon), equivalently all positive differences are distinct.
#[must_use]
pub fn is_sidon(values: &[u32]) -> bool {
    let mut v: Vec<u64> = values.iter().map(|x| u64::from(*x)).collect();
    v.sort_unstable();
    if v.windows(2).any(|w| w.first() == w.get(1)) {
        return false;
    }
    let mut sums: Vec<u64> = Vec::with_capacity(v.len() * (v.len() + 1) / 2);
    for (i, a) in v.iter().enumerate() {
        for b in v.iter().skip(i) {
            sums.push(a + b);
        }
    }
    sums.sort_unstable();
    sums.windows(2).all(|w| w.first() != w.get(1))
}

/// An unsigned 256-bit integer, four little-endian 64-bit limbs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct U256(pub [u64; 4]);

impl PartialOrd for U256 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for U256 {
    fn cmp(&self, other: &Self) -> Ordering {
        for i in (0..4).rev() {
            match self.0[i].cmp(&other.0[i]) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        Ordering::Equal
    }
}

impl U256 {
    /// Zero.
    pub const ZERO: U256 = U256([0; 4]);
    /// One.
    pub const ONE: U256 = U256([1, 0, 0, 0]);

    /// From a `u128`.
    #[must_use]
    pub const fn from_u128(v: u128) -> U256 {
        #[allow(clippy::cast_possible_truncation, reason = "splitting into limbs")]
        U256([v as u64, (v >> 64) as u64, 0, 0])
    }

    /// The low 128 bits.
    #[must_use]
    pub const fn low_u128(&self) -> u128 {
        (self.0[0] as u128) | ((self.0[1] as u128) << 64)
    }

    /// True when the value is 1.
    #[must_use]
    pub fn is_one(&self) -> bool {
        *self == U256::ONE
    }

    /// True when odd.
    #[must_use]
    pub const fn is_odd(&self) -> bool {
        self.0[0] & 1 == 1
    }

    /// Number of significant bits (0 for zero).
    #[must_use]
    pub fn bit_len(&self) -> u32 {
        for i in (0..4).rev() {
            if self.0[i] != 0 {
                // i < 4, so the product stays far below u32::MAX.
                return 64 * u32::try_from(i).unwrap_or(0) + (64 - self.0[i].leading_zeros());
            }
        }
        0
    }

    /// self >> 1.
    #[must_use]
    pub fn shr1(&self) -> U256 {
        let l = self.0;
        U256([(l[0] >> 1) | (l[1] << 63), (l[1] >> 1) | (l[2] << 63), (l[2] >> 1) | (l[3] << 63), l[3] >> 1])
    }

    /// self >> s for s < 256.
    #[must_use]
    pub fn shr(&self, s: u32) -> U256 {
        if s >= 256 {
            return U256::ZERO;
        }
        let (limbs, bits) = ((s / 64) as usize, s % 64);
        let mut out = [0u64; 4];
        for (i, o) in out.iter_mut().enumerate() {
            let lo = self.0.get(i + limbs).copied().unwrap_or(0);
            let hi = self.0.get(i + limbs + 1).copied().unwrap_or(0);
            *o = if bits == 0 { lo } else { (lo >> bits) | (hi << (64 - bits)) };
        }
        U256(out)
    }

    /// self + other, `None` on overflow past 2^256.
    #[must_use]
    pub fn checked_add(&self, other: &U256) -> Option<U256> {
        let mut out = [0u64; 4];
        let mut carry = false;
        for (i, o) in out.iter_mut().enumerate() {
            let (s1, c1) = self.0[i].overflowing_add(other.0[i]);
            let (s2, c2) = s1.overflowing_add(u64::from(carry));
            *o = s2;
            carry = c1 || c2;
        }
        (!carry).then_some(U256(out))
    }

    /// self + v for a small v, `None` on overflow.
    #[must_use]
    pub fn checked_add_u64(&self, v: u64) -> Option<U256> {
        self.checked_add(&U256([v, 0, 0, 0]))
    }

    /// The top 64 significant bits and the shift s that produced them: self = top · 2^s + rest,
    /// with s = max(0, bit_len − 64).
    #[must_use]
    pub fn top64(&self) -> (u64, u32) {
        let s = self.bit_len().saturating_sub(64);
        (self.shr(s).0[0], s)
    }

    /// Little-endian bytes (32).
    #[must_use]
    pub fn to_le_bytes(&self) -> [u8; 32] {
        let mut b = [0u8; 32];
        for (chunk, limb) in b.as_chunks_mut::<8>().0.iter_mut().zip(self.0) {
            chunk.copy_from_slice(&limb.to_le_bytes());
        }
        b
    }
}

/// log₂ v in 1/65,536-bit units (floor of the normative algorithm): the top 64 bits `top` of v
/// (v = top · 2^s + rest) go through `log2_fixed`, which reads its input as Q16.16, so
/// log₂ v ≈ `log2_fixed(top)` + (16 + s) · 65,536. Exact at powers of two; `log2_fixed` itself keeps
/// the top 32 bits of its input. Zero gives `i64::MIN`.
#[must_use]
pub fn log2_units(v: &U256) -> i64 {
    let (top, s) = v.top64();
    if top == 0 {
        return i64::MIN;
    }
    log2_fixed(top) + (16 + i64::from(s)) * 65_536
}

#[cfg(test)]
mod tests;
