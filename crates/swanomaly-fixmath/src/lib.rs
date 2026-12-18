//! # swanomaly-fixmath
//!
//! Deterministic fixed-point arithmetic for reference simulators, engines, ZK guests and
//! consensus (§9.4):
//!
//! - [`Fx64`]: Q32.32 in `i64`; [`Fx32`]: Q16.16 in `i32`.
//! - Multiplication widens to `i128` and shifts right arithmetically (floor).
//! - Division is integer floor division.
//! - Overflow must be impossible by range analysis: debug builds assert it, release builds
//!   saturate, identically on every engine.
//! - Transcendental functions (exp, ln, log2, sqrt, sin, cos, tanh) use only integer tables and
//!   polynomials ([`trans`]). No platform maths library and no floating point is ever used.
//! - [`log2_fixed`] is the normative consensus logarithm of Appendix A.2.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
// Inherent `add`/`mul`/… mirror the spec notation (`EPS_IC.mul(x)`, Appendix C.13); the operator
// traits are implemented too and call the same saturating methods.
#![allow(clippy::should_implement_trait)]

pub mod constants;
mod log2;
pub mod trans;

pub use log2::log2_fixed;

use core::fmt;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// Saturates an `i128` to `i64`. Debug builds assert that no saturation happens, because range
/// analysis must make overflow impossible (§9.4).
#[inline]
#[must_use]
pub fn saturate_i64(v: i128) -> i64 {
    debug_assert!(v >= i128::from(i64::MIN) && v <= i128::from(i64::MAX), "fixmath overflow: {v}");
    if v > i128::from(i64::MAX) {
        i64::MAX
    } else if v < i128::from(i64::MIN) {
        i64::MIN
    } else {
        // In range: the cast is exact.
        #[allow(clippy::cast_possible_truncation)]
        let r = v as i64;
        r
    }
}

/// Saturates an `i64` to `i32` with the same debug-assert rule.
#[inline]
#[must_use]
pub fn saturate_i32(v: i64) -> i32 {
    debug_assert!(i32::try_from(v).is_ok(), "fixmath overflow: {v}");
    if v > i64::from(i32::MAX) {
        i32::MAX
    } else if v < i64::from(i32::MIN) {
        i32::MIN
    } else {
        #[allow(clippy::cast_possible_truncation)]
        let r = v as i32;
        r
    }
}

/// Floor division of `i128` (rounds toward negative infinity). `d` must not be zero.
#[inline]
#[must_use]
pub fn floor_div_i128(n: i128, d: i128) -> i128 {
    debug_assert!(d != 0, "fixmath division by zero");
    if d == 0 {
        return if n >= 0 { i128::MAX } else { i128::MIN };
    }
    let q = n.wrapping_div(d);
    let r = n.wrapping_rem(d);
    if r != 0 && ((r < 0) != (d < 0)) { q.wrapping_sub(1) } else { q }
}

/// Q32.32 fixed-point number stored in an `i64`.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Fx64(i64);

impl Fx64 {
    /// Fractional bits.
    pub const FRAC_BITS: u32 = 32;
    /// 0.
    pub const ZERO: Fx64 = Fx64(0);
    /// 1.
    pub const ONE: Fx64 = Fx64(1 << 32);
    /// 0.5.
    pub const HALF: Fx64 = Fx64(1 << 31);
    /// 2.
    pub const TWO: Fx64 = Fx64(2 << 32);
    /// Smallest positive value, 2^-32.
    pub const EPSILON: Fx64 = Fx64(1);
    /// Largest value.
    pub const MAX: Fx64 = Fx64(i64::MAX);
    /// Smallest value.
    pub const MIN: Fx64 = Fx64(i64::MIN);
    /// π.
    pub const PI: Fx64 = Fx64(constants::PI_Q32);
    /// 2π.
    pub const TWO_PI: Fx64 = Fx64(constants::TWO_PI_Q32);
    /// π/2.
    pub const HALF_PI: Fx64 = Fx64(constants::HALF_PI_Q32);
    /// ln 2.
    pub const LN2: Fx64 = Fx64(constants::LN2_Q32);
    /// e.
    pub const E: Fx64 = Fx64(constants::E_Q32);

    /// From the raw Q32.32 integer.
    #[inline]
    #[must_use]
    pub const fn from_raw(raw: i64) -> Fx64 {
        Fx64(raw)
    }

    /// The raw Q32.32 integer.
    #[inline]
    #[must_use]
    pub const fn raw(self) -> i64 {
        self.0
    }

    /// From an integer (exact).
    #[inline]
    #[must_use]
    pub const fn from_int(n: i32) -> Fx64 {
        Fx64((n as i64) << 32)
    }

    /// From a ratio `num / den`, floor. `den` must not be zero.
    #[inline]
    #[must_use]
    pub fn from_ratio(num: i64, den: i64) -> Fx64 {
        Fx64(saturate_i64(floor_div_i128(i128::from(num) << 32, i128::from(den))))
    }

    /// Integer part, floor.
    #[inline]
    #[must_use]
    pub const fn floor_int(self) -> i64 {
        self.0 >> 32
    }

    /// Fractional part in [0, 1).
    #[inline]
    #[must_use]
    pub const fn fract(self) -> Fx64 {
        Fx64(self.0 & 0xFFFF_FFFF)
    }

    /// Saturating addition (debug-asserted).
    #[inline]
    #[must_use]
    pub fn add(self, o: Fx64) -> Fx64 {
        Fx64(saturate_i64(i128::from(self.0) + i128::from(o.0)))
    }

    /// Saturating subtraction (debug-asserted).
    #[inline]
    #[must_use]
    pub fn sub(self, o: Fx64) -> Fx64 {
        Fx64(saturate_i64(i128::from(self.0) - i128::from(o.0)))
    }

    /// Q32.32 product: widen to `i128`, multiply, arithmetic shift right by 32 (floor).
    #[inline]
    #[must_use]
    pub fn mul(self, o: Fx64) -> Fx64 {
        Fx64(saturate_i64((i128::from(self.0) * i128::from(o.0)) >> 32))
    }

    /// Floor division. Division by zero is impossible by range analysis; release builds
    /// saturate.
    #[inline]
    #[must_use]
    pub fn div(self, o: Fx64) -> Fx64 {
        Fx64(saturate_i64(floor_div_i128(i128::from(self.0) << 32, i128::from(o.0))))
    }

    /// Multiplication by an integer.
    #[inline]
    #[must_use]
    pub fn mul_int(self, n: i64) -> Fx64 {
        Fx64(saturate_i64(i128::from(self.0) * i128::from(n)))
    }

    /// Floor division by an integer.
    #[inline]
    #[must_use]
    pub fn div_int(self, n: i64) -> Fx64 {
        Fx64(saturate_i64(floor_div_i128(i128::from(self.0), i128::from(n))))
    }

    /// Negation (saturating at `MIN`).
    #[inline]
    #[must_use]
    pub fn neg(self) -> Fx64 {
        Fx64(saturate_i64(-i128::from(self.0)))
    }

    /// Absolute value (saturating at `MIN`).
    #[inline]
    #[must_use]
    pub fn abs(self) -> Fx64 {
        if self.0 < 0 { self.neg() } else { self }
    }

    /// Minimum.
    #[inline]
    #[must_use]
    pub fn min(self, o: Fx64) -> Fx64 {
        if self <= o { self } else { o }
    }

    /// Maximum.
    #[inline]
    #[must_use]
    pub fn max(self, o: Fx64) -> Fx64 {
        if self >= o { self } else { o }
    }

    /// Clamp to `[lo, hi]`.
    #[inline]
    #[must_use]
    pub fn clamp(self, lo: Fx64, hi: Fx64) -> Fx64 {
        self.max(lo).min(hi)
    }

    /// Conversion to Q16.16 (floor, saturating).
    #[inline]
    #[must_use]
    pub fn to_fx32(self) -> Fx32 {
        Fx32(saturate_i32(self.0 >> 16))
    }

    /// Conversion to a Q8.8 `i16` rounded to nearest: `saturate((x + 2^23) >> 24)`, as used by
    /// checkpoint quantisation (Appendix C.3). Saturation here is part of the format, not an
    /// overflow, so it is not debug-asserted.
    #[inline]
    #[must_use]
    pub fn to_q8_8_round(self) -> i16 {
        let v = (i128::from(self.0) + (1 << 23)) >> 24;
        let clamped = v.clamp(i128::from(i16::MIN), i128::from(i16::MAX));
        #[allow(clippy::cast_possible_truncation)]
        let r = clamped as i16;
        r
    }

    /// Little-endian bytes of the raw value.
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 8] {
        self.0.to_le_bytes()
    }
}

impl Add for Fx64 {
    type Output = Fx64;
    #[inline]
    fn add(self, o: Fx64) -> Fx64 {
        Fx64::add(self, o)
    }
}
impl Sub for Fx64 {
    type Output = Fx64;
    #[inline]
    fn sub(self, o: Fx64) -> Fx64 {
        Fx64::sub(self, o)
    }
}
impl Mul for Fx64 {
    type Output = Fx64;
    #[inline]
    fn mul(self, o: Fx64) -> Fx64 {
        Fx64::mul(self, o)
    }
}
impl Div for Fx64 {
    type Output = Fx64;
    #[inline]
    fn div(self, o: Fx64) -> Fx64 {
        Fx64::div(self, o)
    }
}
impl Neg for Fx64 {
    type Output = Fx64;
    #[inline]
    fn neg(self) -> Fx64 {
        Fx64::neg(self)
    }
}
impl AddAssign for Fx64 {
    #[inline]
    fn add_assign(&mut self, o: Fx64) {
        *self = Fx64::add(*self, o);
    }
}
impl SubAssign for Fx64 {
    #[inline]
    fn sub_assign(&mut self, o: Fx64) {
        *self = Fx64::sub(*self, o);
    }
}

impl fmt::Debug for Fx64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fx64({}+{}/2^32)", self.floor_int(), self.fract().0)
    }
}

/// Q16.16 fixed-point number stored in an `i32`.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Fx32(i32);

impl Fx32 {
    /// Fractional bits.
    pub const FRAC_BITS: u32 = 16;
    /// 0.
    pub const ZERO: Fx32 = Fx32(0);
    /// 1.
    pub const ONE: Fx32 = Fx32(1 << 16);
    /// Largest value.
    pub const MAX: Fx32 = Fx32(i32::MAX);
    /// Smallest value.
    pub const MIN: Fx32 = Fx32(i32::MIN);

    /// From the raw Q16.16 integer.
    #[inline]
    #[must_use]
    pub const fn from_raw(raw: i32) -> Fx32 {
        Fx32(raw)
    }

    /// The raw Q16.16 integer.
    #[inline]
    #[must_use]
    pub const fn raw(self) -> i32 {
        self.0
    }

    /// From an integer (saturating, debug-asserted).
    #[inline]
    #[must_use]
    pub fn from_int(n: i16) -> Fx32 {
        Fx32(i32::from(n) << 16)
    }

    /// Saturating addition.
    #[inline]
    #[must_use]
    pub fn add(self, o: Fx32) -> Fx32 {
        Fx32(saturate_i32(i64::from(self.0) + i64::from(o.0)))
    }

    /// Saturating subtraction.
    #[inline]
    #[must_use]
    pub fn sub(self, o: Fx32) -> Fx32 {
        Fx32(saturate_i32(i64::from(self.0) - i64::from(o.0)))
    }

    /// Q16.16 product: widen to `i64`, shift right by 16 (floor).
    #[inline]
    #[must_use]
    pub fn mul(self, o: Fx32) -> Fx32 {
        Fx32(saturate_i32((i64::from(self.0) * i64::from(o.0)) >> 16))
    }

    /// Floor division.
    #[inline]
    #[must_use]
    pub fn div(self, o: Fx32) -> Fx32 {
        let q = floor_div_i128(i128::from(self.0) << 16, i128::from(o.0));
        Fx32(saturate_i32(saturate_i64(q)))
    }

    /// Conversion to Q32.32 (exact).
    #[inline]
    #[must_use]
    pub fn to_fx64(self) -> Fx64 {
        Fx64(i64::from(self.0) << 16)
    }

    /// Little-endian bytes of the raw value.
    #[inline]
    #[must_use]
    pub const fn to_le_bytes(self) -> [u8; 4] {
        self.0.to_le_bytes()
    }
}

impl Add for Fx32 {
    type Output = Fx32;
    #[inline]
    fn add(self, o: Fx32) -> Fx32 {
        Fx32::add(self, o)
    }
}
impl Sub for Fx32 {
    type Output = Fx32;
    #[inline]
    fn sub(self, o: Fx32) -> Fx32 {
        Fx32::sub(self, o)
    }
}
impl Mul for Fx32 {
    type Output = Fx32;
    #[inline]
    fn mul(self, o: Fx32) -> Fx32 {
        Fx32::mul(self, o)
    }
}
impl Div for Fx32 {
    type Output = Fx32;
    #[inline]
    fn div(self, o: Fx32) -> Fx32 {
        Fx32::div(self, o)
    }
}

impl fmt::Debug for Fx32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fx32({}+{}/2^16)", self.0 >> 16, self.0 & 0xFFFF)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn basic_values() {
        assert_eq!(Fx64::from_int(3).mul(Fx64::from_int(4)), Fx64::from_int(12));
        assert_eq!(Fx64::from_int(1).div(Fx64::from_int(4)).raw(), 1 << 30);
        assert_eq!(Fx64::from_ratio(1, 3).raw(), 1_431_655_765);
        assert_eq!(Fx64::from_ratio(-1, 3).raw(), -1_431_655_766, "floor, not truncation");
    }

    #[test]
    fn mul_floors_toward_negative_infinity() {
        // -1 ulp * 0.5 = -0.5 ulp -> floor -> -1 ulp
        assert_eq!(Fx64::from_raw(-1).mul(Fx64::HALF).raw(), -1);
        assert_eq!(Fx64::from_raw(1).mul(Fx64::HALF).raw(), 0);
    }

    #[test]
    fn floor_div_matches_definition() {
        for (n, d, q) in [(7, 2, 3), (-7, 2, -4), (7, -2, -4), (-7, -2, 3), (6, 3, 2), (-6, 3, -2)] {
            assert_eq!(floor_div_i128(n, d), q, "{n}/{d}");
        }
    }

    #[test]
    fn q8_8_rounding() {
        assert_eq!(Fx64::from_int(1).to_q8_8_round(), 256);
        assert_eq!(Fx64::from_ratio(1, 512).to_q8_8_round(), 1, "0.5 ulp rounds up");
        assert_eq!(Fx64::from_int(200).to_q8_8_round(), i16::MAX, "saturates");
        assert_eq!(Fx64::from_int(-200).to_q8_8_round(), i16::MIN);
    }

    #[test]
    fn fx32_round_trip() {
        let a = Fx32::from_int(5).div(Fx32::from_int(2));
        assert_eq!(a.raw(), 5 << 15);
        assert_eq!(a.to_fx64().to_fx32(), a);
        assert_eq!(Fx32::from_int(3).mul(Fx32::from_int(-2)), Fx32::from_int(-6));
    }

    proptest! {
        #[test]
        fn add_sub_inverse(a in -(1i64 << 50)..(1i64 << 50), b in -(1i64 << 50)..(1i64 << 50)) {
            let (x, y) = (Fx64::from_raw(a), Fx64::from_raw(b));
            prop_assert_eq!((x + y) - y, x);
        }

        #[test]
        fn mul_commutes(a in -(1i64 << 40)..(1i64 << 40), b in -(1i64 << 40)..(1i64 << 40)) {
            let (x, y) = (Fx64::from_raw(a), Fx64::from_raw(b));
            prop_assert_eq!(x * y, y * x);
        }

        #[test]
        fn div_then_mul_is_close(a in 1i64..(1i64 << 50), b in (1i64 << 20)..(1i64 << 45)) {
            let (x, y) = (Fx64::from_raw(a), Fx64::from_raw(b));
            let back = (x / y) * y;
            prop_assert!((back.raw() - x.raw()).abs() <= (b >> 32) + 2);
        }
    }
}
