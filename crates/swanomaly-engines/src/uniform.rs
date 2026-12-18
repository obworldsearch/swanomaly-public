//! 32-bit uniform sources and the conversions every engine shares.
//!
//! An engine never calls a PRNG directly: it draws 32-bit words from a [`UniformSource`]. A
//! `swanomaly-prng` substream is one; a [`Perturbed`] source wraps a substream with one of the two
//! robustness perturbations the TDDs use for noise-driven and stable tables (ADR 0048):
//!
//! - **shift modulo 1** (GEO-08 §7, MAT-03 §7, MAT-09 §7, founder decision 2): each uniform u
//!   becomes u + ε v (mod 1), v an independent uniform of the variant substream;
//! - **replacement** (the batch 5 rule for discrete draws, INF-08 §7): each uniform is replaced, with
//!   probability ε_r, by a fresh uniform of the variant substream.
//!
//! Engine conventions (ADR 0057, a TDD may override them): a word w maps to w / 2^32 ∈ [0, 1) or
//! (w + 1) / 2^32 ∈ (0, 1] exactly as `swanomaly-prng`; the shift adds floor(ε_q · v / 2^32) to w
//! with wrapping (ε in Q0.32); the replacement always consumes two words of the variant substream
//! per perturbed uniform (decision word d, then the fresh word r; replaced when d < ε_q), so the
//! variant substream stays aligned whatever the decisions.

use core::cell::RefCell;

use swanomaly_fixmath::{Fx64, trans};
use swanomaly_prng::Prng;

use crate::EngineError;

/// First substream id of the robustness variants: variant j (1 … 8) uses substream 16 + j in every
/// TDD drafted so far.
pub const VARIANT_SUBSTREAM_BASE: u64 = 16;

/// A source of 32-bit uniform words.
pub trait UniformSource {
    /// Next word, uniform on 0 … 2^32 − 1.
    fn next_word(&mut self) -> u32;
}

impl UniformSource for Prng {
    #[inline]
    fn next_word(&mut self) -> u32 {
        self.next_u32()
    }
}

impl<T: UniformSource + ?Sized> UniformSource for &mut T {
    #[inline]
    fn next_word(&mut self) -> u32 {
        (**self).next_word()
    }
}

/// w / 2^32 ∈ [0, 1), as `Prng::unit_closed_open`.
#[inline]
#[must_use]
pub fn unit_closed_open(w: u32) -> Fx64 {
    Fx64::from_raw(i64::from(w))
}

/// (w + 1) / 2^32 ∈ (0, 1], as `Prng::unit_open_closed` (Appendix C.4, u1).
#[inline]
#[must_use]
pub fn unit_open_closed(w: u32) -> Fx64 {
    Fx64::from_raw(i64::from(w) + 1)
}

/// Index floor(w · n / 2^32) ∈ [0, n): one word per index, so a perturbed word perturbs the index
/// (bias at most n / 2^32 per value). `n = 0` returns 0.
#[inline]
#[must_use]
pub fn index_from_word(w: u32, n: u32) -> u32 {
    // The product is below 2^64 and the shift leaves a value below n.
    #[allow(clippy::cast_possible_truncation)]
    let i = ((u64::from(w) * u64::from(n)) >> 32) as u32;
    i
}

/// Bernoulli draw: true when w / 2^32 < p (one word). p ≤ 0 is never true, p ≥ 1 always.
#[inline]
pub fn bernoulli<S: UniformSource + ?Sized>(src: &mut S, p: Fx64) -> bool {
    unit_closed_open(src.next_word()) < p
}

/// Unit-rate exponential −ln u with u = (w + 1) / 2^32 ∈ (0, 1], so the result lies in
/// [0, 32 ln 2] ≈ [0, 22.18] (one word).
#[inline]
pub fn unit_exponential<S: UniformSource + ?Sized>(src: &mut S) -> Fx64 {
    trans::ln(unit_open_closed(src.next_word())).neg()
}

/// A pair of standard normals by Box–Muller, bit-identical to `Prng::standard_normal_pair`
/// (Appendix C.4): u1 = (w1 + 1) / 2^32, u2 = w2 / 2^32, r = sqrt(−2 ln u1), θ = 2π u2.
pub fn normal_pair<S: UniformSource + ?Sized>(src: &mut S) -> (Fx64, Fx64) {
    let u1 = unit_open_closed(src.next_word());
    let u2 = unit_closed_open(src.next_word());
    let r = trans::sqrt(trans::ln(u1).mul_int(-2));
    let theta = Fx64::TWO_PI.mul(u2);
    let (s, c) = trans::sin_cos(theta);
    (r.mul(c), r.mul(s))
}

/// The two robustness perturbations of drawn uniforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerturbationKind {
    /// u + ε v (mod 1).
    Shift,
    /// Replaced by a fresh uniform with probability ε.
    Replace,
}

/// A robustness perturbation: the variant substream, ε and the kind. One perturbation can wrap
/// several base substreams; their perturbed draws then consume the variant substream in the order
/// they happen (GEO-08 perturbs substreams 1 and 2 from one substream 16 + j).
pub struct Perturbation {
    stream: RefCell<Prng>,
    eps_q32: u32,
    kind: PerturbationKind,
}

impl Perturbation {
    /// Variant `j` (≥ 1) of `seed`: substream 16 + j, size ε ∈ [0, 1].
    pub fn new(seed: &[u8; 32], j: u16, eps: Fx64, kind: PerturbationKind) -> Result<Perturbation, EngineError> {
        if j == 0 || eps < Fx64::ZERO || eps > Fx64::ONE {
            return Err(EngineError::BadParameter);
        }
        let eps_q32 = u32::try_from(eps.raw()).unwrap_or(u32::MAX);
        let stream = Prng::substream(seed, VARIANT_SUBSTREAM_BASE + u64::from(j));
        Ok(Perturbation { stream: RefCell::new(stream), eps_q32, kind })
    }

    /// Wraps a base source.
    pub fn wrap<S: UniformSource>(&self, base: S) -> Perturbed<'_, S> {
        Perturbed { base, perturbation: self }
    }

    fn apply(&self, w: u32) -> u32 {
        let mut stream = self.stream.borrow_mut();
        match self.kind {
            PerturbationKind::Shift => {
                // floor(ε_q · v / 2^32) < 2^32.
                #[allow(clippy::cast_possible_truncation)]
                let delta = ((u64::from(self.eps_q32) * u64::from(stream.next_u32())) >> 32) as u32;
                w.wrapping_add(delta)
            }
            PerturbationKind::Replace => {
                let decision = stream.next_u32();
                let fresh = stream.next_u32();
                if decision < self.eps_q32 { fresh } else { w }
            }
        }
    }
}

/// A base source seen through a [`Perturbation`].
pub struct Perturbed<'p, S> {
    base: S,
    perturbation: &'p Perturbation,
}

impl<S: UniformSource> UniformSource for Perturbed<'_, S> {
    fn next_word(&mut self) -> u32 {
        let w = self.base.next_word();
        self.perturbation.apply(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_match_the_prng() {
        let mut a = Prng::substream(&[5; 32], 3);
        let mut b = Prng::substream(&[5; 32], 3);
        for _ in 0..1_000 {
            let w = a.next_u32();
            assert_eq!(unit_closed_open(w), b.unit_closed_open());
        }
        let mut c = Prng::substream(&[6; 32], 1);
        let mut d = Prng::substream(&[6; 32], 1);
        for _ in 0..500 {
            assert_eq!(normal_pair(&mut c), d.standard_normal_pair());
        }
        assert_eq!(index_from_word(u32::MAX, 10), 9);
        assert_eq!(index_from_word(0, 10), 0);
        assert_eq!(index_from_word(123, 0), 0);
        let e = unit_exponential(&mut Prng::substream(&[0; 32], 0));
        assert!(e >= Fx64::ZERO && e < Fx64::from_int(23));
    }

    #[test]
    fn zero_perturbation_is_the_identity_and_full_replacement_replaces() {
        let seed = [9u8; 32];
        for kind in [PerturbationKind::Shift, PerturbationKind::Replace] {
            let p = Perturbation::new(&seed, 1, Fx64::ZERO, kind).unwrap();
            let mut wrapped = p.wrap(Prng::substream(&seed, 1));
            let mut plain = Prng::substream(&seed, 1);
            for _ in 0..1_000 {
                assert_eq!(wrapped.next_word(), plain.next_u32());
            }
        }
        let p = Perturbation::new(&seed, 2, Fx64::ONE, PerturbationKind::Replace).unwrap();
        let mut wrapped = p.wrap(Prng::substream(&seed, 1));
        let mut plain = Prng::substream(&seed, 1);
        let same = (0..1_000).filter(|_| wrapped.next_word() == plain.next_u32()).count();
        assert!(same < 3, "{same}");
        assert!(Perturbation::new(&seed, 0, Fx64::ZERO, PerturbationKind::Shift).is_err());
        assert!(Perturbation::new(&seed, 1, Fx64::TWO, PerturbationKind::Shift).is_err());
    }

    #[test]
    fn small_shift_moves_uniforms_by_at_most_eps() {
        let seed = [1u8; 32];
        let eps = Fx64::from_ratio(1, 1_000);
        let p = Perturbation::new(&seed, 3, eps, PerturbationKind::Shift).unwrap();
        let mut wrapped = p.wrap(Prng::substream(&seed, 2));
        let mut plain = Prng::substream(&seed, 2);
        for _ in 0..10_000 {
            let (a, b) = (wrapped.next_word(), plain.next_u32());
            let d = a.wrapping_sub(b);
            assert!(i64::from(d) <= eps.raw());
        }
    }

    #[test]
    fn one_perturbation_feeds_two_substreams_in_draw_order() {
        let seed = [2u8; 32];
        let eps = Fx64::from_ratio(1, 10);
        let p = Perturbation::new(&seed, 1, eps, PerturbationKind::Shift).unwrap();
        let mut s1 = p.wrap(Prng::substream(&seed, 1));
        let mut s2 = p.wrap(Prng::substream(&seed, 2));
        let (a, b) = (s1.next_word(), s2.next_word());
        let mut v = Prng::substream(&seed, VARIANT_SUBSTREAM_BASE + 1);
        let shift = |w: u32, v: u32| {
            #[allow(clippy::cast_possible_truncation)]
            let d = ((u64::from(u32::try_from(eps.raw()).unwrap()) * u64::from(v)) >> 32) as u32;
            w.wrapping_add(d)
        };
        assert_eq!(a, shift(Prng::substream(&seed, 1).next_u32(), v.next_u32()));
        assert_eq!(b, shift(Prng::substream(&seed, 2).next_u32(), v.next_u32()));
    }
}
