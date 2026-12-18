//! Fixed-point symmetric eigensolver shared by MTH-10 and MTH-06 (batch 10 decision sheet,
//! "shared models"): Householder tridiagonalisation and Sturm-sequence bisection in integer
//! arithmetic, with inverse iteration for one eigenvector.
//!
//! Methods: Martin, Reinsch & Wilkinson 1968 (Householder tridiagonalisation,
//! DOI 10.1007/BF02161841) and bisection with a Sturm sequence (EISPACK TRIDIB), as the TDDs
//! cite them. Entries are Q16.48 in `i64`, products in `i128`; every rounding is the floor of an
//! integer operation, so all platforms give the same bits. The caller keeps the Frobenius norm of
//! the matrix below 2⁷ (checked), which bounds every intermediate value.

#![allow(clippy::many_single_char_names, reason = "variables follow the textbook notation (A, u, p, w, K)")]

use alloc::vec;
use alloc::vec::Vec;

/// Fraction bits of the matrix entries.
pub const FRAC: u32 = 48;
/// One in Q16.48.
pub const ONE: i64 = 1 << FRAC;
/// Largest order.
pub const MAX_ORDER: usize = 64;
/// Bound on |entry| of the input times the order, in units: keeps every product in range.
const NORM_BOUND: i128 = 1 << 7;

/// floor(sqrt(v)) of an unsigned 128-bit integer.
#[must_use]
pub fn isqrt_u128(v: u128) -> u128 {
    v.isqrt()
}

/// Product of two Q16.48 values, floored.
#[inline]
fn mul(a: i64, b: i64) -> i64 {
    #[allow(clippy::cast_possible_truncation, reason = "bounded by the norm check")]
    {
        ((i128::from(a) * i128::from(b)) >> FRAC) as i64
    }
}

fn narrow(v: i128) -> Option<i64> {
    i64::try_from(v).ok()
}

/// A symmetric tridiagonal matrix and the reflections that led to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tridiagonal {
    /// Diagonal, Q16.48.
    pub diagonal: Vec<i64>,
    /// Subdiagonal (one entry fewer), Q16.48.
    pub off: Vec<i64>,
    /// Unit Householder vectors: reflection k acts on indices k + 1 and above (empty when the
    /// column was already reduced).
    reflections: Vec<Vec<i64>>,
}

/// Reduces the symmetric matrix `a` (row-major, order n, Q16.48) to tridiagonal form. `step` is
/// called after reflection k with (k, d_k, e_k, row k + 1 of the trailing block) and may stop the
/// reduction by returning `None`. Returns `None` for a wrong shape or a norm above the bound.
#[must_use]
pub fn tridiagonalise(
    mut a: Vec<i64>,
    n: usize,
    mut step: impl FnMut(usize, i64, i64, &[i64]) -> Option<()>,
) -> Option<Tridiagonal> {
    if !(2..=MAX_ORDER).contains(&n) || a.len() != n * n {
        return None;
    }
    let frobenius: u128 = a.iter().map(|v| u128::from(v.unsigned_abs()).pow(2)).sum();
    if frobenius >= u128::try_from(NORM_BOUND << FRAC).ok()?.pow(2) {
        return None;
    }
    let mut diagonal = vec![0i64; n];
    let mut off = vec![0i64; n - 1];
    let mut reflections = Vec::with_capacity(n.saturating_sub(2));
    for k in 0..n - 2 {
        let m = n - k - 1;
        let mut v: Vec<i64> = (0..m).map(|i| a[(k + 1 + i) * n + k]).collect();
        diagonal[k] = a[k * n + k];
        let mut unit = Vec::new();
        if v.iter().skip(1).all(|x| *x == 0) {
            off[k] = v[0];
        } else {
            // The reflection depends only on the column's direction: scale it up so that its
            // largest entry has 55 bits, else a column of rounding noise loses its precision.
            let largest = v.iter().map(|x| x.unsigned_abs()).max()?;
            let shift = 55u32.saturating_sub(64 - largest.leading_zeros());
            for x in &mut v {
                *x <<= shift;
            }
            let sigma: u128 = v.iter().map(|x| u128::from(x.unsigned_abs()).pow(2)).sum();
            let norm = narrow(i128::try_from(isqrt_u128(sigma)).ok()?)?;
            let alpha = if v[0] >= 0 { -norm } else { norm };
            off[k] = alpha >> shift;
            v[0] = v[0].checked_sub(alpha)?;
            let length: u128 = v.iter().map(|x| u128::from(x.unsigned_abs()).pow(2)).sum();
            let length = i128::try_from(isqrt_u128(length)).ok()?;
            if length == 0 {
                return None;
            }
            for x in &mut v {
                *x = narrow((i128::from(*x) << FRAC) / length)?;
            }
            // p = A u, K = u·p, w = p − K u, A ← A − 2 (u wᵀ + w uᵀ).
            let mut p = vec![0i64; m];
            for (i, pi) in p.iter_mut().enumerate() {
                let row = &a[(k + 1 + i) * n + k + 1..(k + 2 + i) * n];
                let sum: i128 = row.iter().zip(&v).map(|(x, u)| i128::from(*x) * i128::from(*u)).sum();
                *pi = narrow(sum >> FRAC)?;
            }
            let dot: i128 = v.iter().zip(&p).map(|(u, q)| i128::from(*u) * i128::from(*q)).sum();
            let big_k = narrow(dot >> FRAC)?;
            let w: Vec<i64> = p.iter().zip(&v).map(|(q, u)| q - mul(big_k, *u)).collect();
            for i in 0..m {
                for j in i..m {
                    let delta = 2 * (mul(v[i], w[j]) + mul(w[i], v[j]));
                    let x = a[(k + 1 + i) * n + k + 1 + j].checked_sub(delta)?;
                    a[(k + 1 + i) * n + k + 1 + j] = x;
                    a[(k + 1 + j) * n + k + 1 + i] = x;
                }
            }
            unit = v;
        }
        reflections.push(unit);
        step(k, diagonal[k], off[k], &a[(k + 1) * n + k + 1..(k + 2) * n])?;
    }
    diagonal[n - 2] = a[(n - 2) * n + n - 2];
    diagonal[n - 1] = a[(n - 1) * n + n - 1];
    off[n - 2] = a[(n - 1) * n + n - 2];
    Some(Tridiagonal { diagonal, off, reflections })
}

impl Tridiagonal {
    /// Number of eigenvalues strictly below x (Sturm count: negative pivots of T − x I; a zero
    /// pivot counts as negative and is replaced by the smallest negative value).
    #[must_use]
    pub fn count_below(&self, x: i64) -> usize {
        let mut count = 0;
        let mut q: i128 = 1;
        for (i, d) in self.diagonal.iter().enumerate() {
            let mut next = i128::from(*d) - i128::from(x);
            if i > 0 {
                let e = i128::from(self.off[i - 1]);
                next -= e * e / q;
            }
            if next == 0 {
                next = -1;
            }
            count += usize::from(next < 0);
            q = next;
        }
        count
    }

    /// The k-th largest eigenvalue (k = 0 is the largest) by `halvings` bisections of
    /// [lo, hi], which must contain it: the pair (lower, upper) bracket.
    #[must_use]
    pub fn eigenvalue_from_top(&self, k: usize, lo: i64, hi: i64, halvings: u32) -> (i64, i64) {
        let below_wanted = self.diagonal.len().saturating_sub(k + 1);
        let (mut lo, mut hi) = (lo, hi);
        for _ in 0..halvings {
            let mid = lo + ((hi - lo) >> 1);
            if self.count_below(mid) > below_wanted {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        (lo, hi)
    }

    /// Unit eigenvector (Q16.48, in the basis of the input matrix) of the largest eigenvalue:
    /// `iterations` inverse iterations on μ I − T with μ above it, then the reflections in
    /// reverse. `None` if μ is not above every eigenvalue.
    #[must_use]
    pub fn top_vector(&self, mu: i64, iterations: u32) -> Option<Vec<i64>> {
        let n = self.diagonal.len();
        // LDLᵀ of the positive definite μ I − T: pivots, in Q16.48 held in i128.
        let mut pivot = vec![0i128; n];
        let mut factor = vec![0i128; n];
        for i in 0..n {
            let mut p = i128::from(mu) - i128::from(self.diagonal[i]);
            if i > 0 {
                let e = -i128::from(self.off[i - 1]);
                factor[i] = (e << FRAC) / pivot[i - 1];
                p -= (factor[i] * e) >> FRAC;
            }
            if p <= 0 {
                return None;
            }
            pivot[i] = p;
        }
        let mut z = vec![ONE >> 3; n];
        for _ in 0..iterations {
            let mut y: Vec<i128> = z.iter().map(|v| i128::from(*v)).collect();
            for i in 1..n {
                let carry = factor[i].checked_mul(y[i - 1])? >> FRAC;
                y[i] -= carry;
            }
            for i in 0..n {
                y[i] = y[i].checked_shl(FRAC)? / pivot[i];
            }
            for i in (0..n - 1).rev() {
                let carry = factor[i + 1].checked_mul(y[i + 1])? >> FRAC;
                y[i] -= carry;
            }
            z = normalise(&y)?;
        }
        for (k, u) in self.reflections.iter().enumerate().rev() {
            if u.is_empty() {
                continue;
            }
            let tail = &mut z[k + 1..];
            let dot: i128 = u.iter().zip(tail.iter()).map(|(a, b)| i128::from(*a) * i128::from(*b)).sum();
            let dot = narrow(dot >> FRAC)?;
            for (zi, ui) in tail.iter_mut().zip(u) {
                *zi -= 2 * mul(dot, *ui);
            }
        }
        Some(z)
    }
}

/// Scales a vector to unit length: first by a shift so that the largest component is below 2⁵⁴,
/// then by its integer length.
fn normalise(y: &[i128]) -> Option<Vec<i64>> {
    let largest = y.iter().map(|v| v.unsigned_abs()).max()?;
    let shift = (128 - largest.leading_zeros()).saturating_sub(54);
    let small: Vec<i128> = y.iter().map(|v| v >> shift).collect();
    let length: u128 = small.iter().map(|v| v.unsigned_abs().pow(2)).sum();
    let length = i128::try_from(isqrt_u128(length)).ok()?;
    if length == 0 {
        return None;
    }
    small.iter().map(|v| narrow((v << FRAC) / length)).collect()
}
