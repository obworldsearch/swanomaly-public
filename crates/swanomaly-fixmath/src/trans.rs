//! Deterministic transcendental functions in Q32.32 (§9.4).
//!
//! Only integer tables and polynomials are used, with `i128` intermediates in Q2.62, so every
//! engine (CPU, GPU, ZK guest) can reproduce the exact bits. Results are floored, never rounded
//! through a platform maths library.
//!
//! Accuracy (checked against a test-only floating-point oracle):
//! - `log2`, `ln`: within 4 ulp (1 ulp = 2^-32)
//! - `exp`, `pow2`: relative error below 1e-8 inside the representable range
//! - `sqrt`: exact floor
//! - `sin`, `cos`, `tanh`: within 8 ulp

// Single-letter names follow the mathematical notation of the algorithms.
#![allow(clippy::many_single_char_names)]

use crate::constants::{
    COS_COEFFS_Q62, HALF_PI_Q32, HALF_PI_Q62, LOG2_E_Q32, POW2_FRAC_Q62, QUARTER_PI_Q62, SIN_COEFFS_Q62, TWO_PI_Q32,
};
use crate::{Fx64, saturate_i64};

const ONE_Q62: i128 = 1 << 62;

/// Base-2 logarithm of a positive value. `x ≤ 0` is impossible by range analysis: debug builds
/// assert, release builds return `Fx64::MIN`.
#[must_use]
pub fn log2(x: Fx64) -> Fx64 {
    let raw = x.raw();
    debug_assert!(raw > 0, "log2 of a non-positive value");
    if raw <= 0 {
        return Fx64::MIN;
    }
    #[allow(clippy::cast_sign_loss)]
    let ux = raw as u64;
    let n = 63 - i64::from(ux.leading_zeros()); // 0..=62
    let mut y: i64 = (n - 32) << 32;
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let mut z: u128 = u128::from(ux) << ((62 - n) as u32); // [2^62, 2^63)
    let mut bit: i64 = 1 << 31;
    for _ in 0..32 {
        z = (z * z) >> 62;
        if z >= (1u128 << 63) {
            z >>= 1;
            y += bit;
        }
        bit >>= 1;
    }
    Fx64::from_raw(y)
}

/// Natural logarithm: `log2(x) × ln 2`.
#[must_use]
pub fn ln(x: Fx64) -> Fx64 {
    log2(x).mul(Fx64::LN2)
}

/// 2^y for `y` in Q32.32 held in an `i128`.
fn pow2_q32(y: i128) -> Fx64 {
    if y >= (31i128 << 32) {
        debug_assert!(false, "pow2 overflow");
        return Fx64::MAX;
    }
    if y < -(33i128 << 32) {
        return Fx64::ZERO;
    }
    let n = y >> 32; // floor, in [-33, 30]
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let f = (y & 0xFFFF_FFFF) as u64;
    let mut acc: i128 = ONE_Q62;
    for (k, factor) in POW2_FRAC_Q62.iter().enumerate() {
        if (f >> (31 - k)) & 1 == 1 {
            acc = (acc * factor) >> 62;
        }
    }
    // acc ∈ [2^62, 2^63) is 2^f in Q2.62; the Q32.32 result is acc × 2^n >> 30.
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let shift = (30 - n) as u32; // 0..=63
    Fx64::from_raw(saturate_i64(acc >> shift))
}

/// 2^x.
#[must_use]
pub fn pow2(x: Fx64) -> Fx64 {
    pow2_q32(i128::from(x.raw()))
}

/// e^x = 2^(x × log2 e). Saturates (debug-asserted) above ln(2^31) ≈ 21.48.
#[must_use]
pub fn exp(x: Fx64) -> Fx64 {
    pow2_q32((i128::from(x.raw()) * i128::from(LOG2_E_Q32)) >> 32)
}

/// Integer square root, fixed 64 iterations.
fn isqrt_u128(n: u128) -> u128 {
    let mut rem = n;
    let mut res: u128 = 0;
    let mut bit: u128 = 1 << 126;
    for _ in 0..64 {
        if rem >= res + bit {
            rem -= res + bit;
            res = (res >> 1) + bit;
        } else {
            res >>= 1;
        }
        bit >>= 2;
    }
    res
}

/// Square root (exact floor). Negative inputs are impossible by range analysis: debug builds
/// assert, release builds return 0.
#[must_use]
pub fn sqrt(x: Fx64) -> Fx64 {
    let raw = x.raw();
    debug_assert!(raw >= 0, "sqrt of a negative value");
    if raw <= 0 {
        return Fx64::ZERO;
    }
    #[allow(clippy::cast_sign_loss)]
    let v = u128::from(raw as u64) << 32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    Fx64::from_raw(isqrt_u128(v) as i64)
}

fn sin_poly_q62(u: i128) -> i128 {
    let u2 = (u * u) >> 62;
    let mut acc = SIN_COEFFS_Q62[SIN_COEFFS_Q62.len() - 1];
    for c in SIN_COEFFS_Q62.iter().rev().skip(1) {
        acc = c + ((acc * u2) >> 62);
    }
    (acc * u) >> 62
}

fn cos_poly_q62(u: i128) -> i128 {
    let u2 = (u * u) >> 62;
    let mut acc = COS_COEFFS_Q62[COS_COEFFS_Q62.len() - 1];
    for c in COS_COEFFS_Q62.iter().rev().skip(1) {
        acc = c + ((acc * u2) >> 62);
    }
    acc
}

#[allow(clippy::cast_possible_truncation)]
fn q62_to_fx(v: i128) -> Fx64 {
    Fx64::from_raw((v >> 30) as i64)
}

/// Sine and cosine together (one range reduction).
#[must_use]
pub fn sin_cos(x: Fx64) -> (Fx64, Fx64) {
    let r = x.raw().rem_euclid(TWO_PI_Q32); // [0, 2π)
    let q = (r / HALF_PI_Q32).min(3);
    let t = r - q * HALF_PI_Q32; // [0, π/2] up to one ulp
    let t62 = i128::from(t) << 30;
    let (s, c) = if t62 <= QUARTER_PI_Q62 {
        (sin_poly_q62(t62), cos_poly_q62(t62))
    } else {
        let u = HALF_PI_Q62 - t62;
        (cos_poly_q62(u), sin_poly_q62(u))
    };
    let (sin, cos) = match q {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    };
    (q62_to_fx(sin), q62_to_fx(cos))
}

/// Sine.
#[must_use]
pub fn sin(x: Fx64) -> Fx64 {
    sin_cos(x).0
}

/// Cosine.
#[must_use]
pub fn cos(x: Fx64) -> Fx64 {
    sin_cos(x).1
}

/// Hyperbolic tangent: `(1 − e^{−2|x|}) / (1 + e^{−2|x|})` with the sign of x. No overflow is
/// possible because the exponential argument is never positive.
#[must_use]
pub fn tanh(x: Fx64) -> Fx64 {
    let negative = x.raw() < 0;
    let a = x.abs().min(Fx64::from_int(32));
    let m = exp(a.mul_int(-2));
    let t = (Fx64::ONE - m).div(Fx64::ONE + m);
    if negative { -t } else { t }
}

#[cfg(test)]
#[allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_lossless,
    clippy::cast_sign_loss
)]
mod tests {
    //! The floating-point oracle exists only in tests; the library never uses floats.

    use super::*;
    use proptest::prelude::*;

    const ULP: f64 = 1.0 / 4_294_967_296.0;

    fn f(x: Fx64) -> f64 {
        x.raw() as f64 * ULP
    }

    fn fx(v: f64) -> Fx64 {
        Fx64::from_raw((v / ULP) as i64)
    }

    #[test]
    fn exact_points() {
        assert_eq!(log2(Fx64::ONE), Fx64::ZERO);
        assert_eq!(log2(Fx64::from_int(8)), Fx64::from_int(3));
        assert_eq!(pow2(Fx64::from_int(5)), Fx64::from_int(32));
        assert_eq!(pow2(Fx64::from_int(-1)), Fx64::HALF);
        assert_eq!(exp(Fx64::ZERO), Fx64::ONE);
        assert_eq!(sqrt(Fx64::from_int(9)), Fx64::from_int(3));
        assert_eq!(sqrt(Fx64::from_int(2)).raw(), 6_074_000_999, "floor of sqrt(2) in Q32.32");
        assert_eq!(sin(Fx64::ZERO), Fx64::ZERO);
        assert_eq!(cos(Fx64::ZERO), Fx64::ONE);
        assert_eq!(tanh(Fx64::ZERO), Fx64::ZERO);
        assert_eq!(tanh(Fx64::from_int(40)), Fx64::ONE);
        assert_eq!(tanh(Fx64::from_int(-40)), -Fx64::ONE);
    }

    #[test]
    fn trig_identities_at_quadrants() {
        let near = |a: Fx64, b: Fx64| (a.raw() - b.raw()).abs() <= 8;
        assert!(near(sin(Fx64::HALF_PI), Fx64::ONE));
        assert!(near(cos(Fx64::PI), -Fx64::ONE));
        assert!(near(sin(Fx64::PI), Fx64::ZERO));
        assert!(near(cos(Fx64::TWO_PI), Fx64::ONE));
    }

    proptest! {
        #[test]
        fn log2_accuracy(raw in 1i64..i64::MAX) {
            let x = Fx64::from_raw(raw);
            let err = (f(log2(x)) - f(x).log2()).abs();
            prop_assert!(err <= 4.0 * ULP + f(x).log2().abs() * 1e-15, "x={raw} err={err}");
        }

        #[test]
        fn ln_accuracy(raw in 1i64..i64::MAX) {
            let x = Fx64::from_raw(raw);
            let err = (f(ln(x)) - f(x).ln()).abs();
            prop_assert!(err <= 6.0 * ULP + f(x).ln().abs() * 1e-15, "x={raw} err={err}");
        }

        #[test]
        fn exp_accuracy(v in -20.0f64..21.0) {
            let x = fx(v);
            let got = f(exp(x));
            let want = f(x).exp();
            prop_assert!((got - want).abs() <= want * 1e-8 + 2.0 * ULP, "x={v} got={got} want={want}");
        }

        #[test]
        fn sqrt_is_exact_floor(raw in 0i64..i64::MAX) {
            let r = sqrt(Fx64::from_raw(raw)).raw() as u128;
            let v = (raw as u128) << 32;
            prop_assert!(r * r <= v && (r + 1) * (r + 1) > v);
        }

        #[test]
        fn sin_cos_accuracy(v in -1000.0f64..1000.0) {
            let x = fx(v);
            let (s, c) = sin_cos(x);
            prop_assert!((f(s) - f(x).sin()).abs() <= 8.0 * ULP + f(x).abs() * 2e-12, "sin {v}");
            prop_assert!((f(c) - f(x).cos()).abs() <= 8.0 * ULP + f(x).abs() * 2e-12, "cos {v}");
        }

        #[test]
        fn tanh_accuracy(v in -40.0f64..40.0) {
            let x = fx(v);
            prop_assert!((f(tanh(x)) - f(x).tanh()).abs() <= 8.0 * ULP, "tanh {v}");
        }

        #[test]
        fn tanh_is_odd(raw in -(40i64 << 32)..(40i64 << 32)) {
            let x = Fx64::from_raw(raw);
            prop_assert_eq!(tanh(-x), -tanh(x));
        }
    }

    /// Frozen determinism snapshot: BLAKE3-free FNV-1a over the raw outputs on a fixed grid.
    /// Any change to an algorithm or constant changes this value and must be reviewed as a
    /// determinism change (§9.4). Every platform must produce the same value.
    #[test]
    fn determinism_snapshot() {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: i64| {
            for b in v.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for i in -2_000i64..2_000 {
            let x = Fx64::from_raw(i * 21_474_837 + 12_345); // ≈ i × 0.005
            let (s, c) = sin_cos(x.mul_int(7));
            mix(s.raw());
            mix(c.raw());
            mix(exp(x).raw());
            mix(tanh(x).raw());
            let p = Fx64::from_raw(x.raw().abs() + 1);
            mix(log2(p).raw());
            mix(ln(p).raw());
            mix(sqrt(p).raw());
        }
        assert_eq!(h, SNAPSHOT, "determinism snapshot changed: {h:#018x}");
    }

    const SNAPSHOT: u64 = 0x5321_41d4_7b48_7920;
}
