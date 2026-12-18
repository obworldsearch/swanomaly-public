//! Normative deterministic log2 (Appendix A.2).

/// Normative: log2 of a positive Q16.16 value, result in 1/65,536-bit units (floor).
///
/// This is the algorithm of Appendix A.2 transcribed exactly. The specification asserts
/// `x > 0`; consensus only calls it with `x = floor(Δt × 65,536 / T)` and `Δt ≥ 1`, so
/// `x ≥ 546`. To keep consensus code free of panics, `x == 0` is debug-asserted and returns
/// `i64::MIN` in release builds; that branch is unreachable from consensus.
#[must_use]
pub fn log2_fixed(x: u64) -> i64 {
    debug_assert!(x > 0, "log2_fixed requires x > 0");
    if x == 0 {
        return i64::MIN;
    }
    let n = 63 - i64::from(x.leading_zeros()); // index of the top set bit
    let mut y: i64 = (n - 16) << 16; // integer part
    // Normalise to Q1.31 in [1, 2): z in [2^31, 2^32)
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let mut z: u64 = if n >= 31 { x >> ((n - 31) as u32) } else { x << ((31 - n) as u32) };
    let mut bit: i64 = 1 << 15; // 0.5 in Q16.16
    for _ in 0..16 {
        z = (z * z) >> 31; // z*z < 2^64, stays in range
        if z >= (1u64 << 32) {
            // z >= 2.0
            z >>= 1;
            y += bit;
        }
        bit >>= 1;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powers_of_two_are_exact() {
        assert_eq!(log2_fixed(65_536), 0);
        assert_eq!(log2_fixed(131_072), 65_536);
        assert_eq!(log2_fixed(32_768), -65_536);
        assert_eq!(log2_fixed(1), -16 * 65_536);
        assert_eq!(log2_fixed(1 << 40), 24 * 65_536);
    }

    #[test]
    fn per_table_correction_inputs() {
        // x = floor(Δt × 65,536 / 120) for the clamp bounds of §6.8.
        let at = |dt: u64| log2_fixed(dt * 65_536 / 120);
        assert_eq!(at(120), 0);
        assert_eq!(at(240), 65_536);
        assert_eq!(at(60), -65_536);
        assert!(at(1) < at(2) && at(719) < at(720));
    }

    #[test]
    #[allow(clippy::float_arithmetic, clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    fn matches_float_oracle_within_one_unit() {
        // Test-only oracle: floating point never appears in the library itself.
        let mut x: u64 = 1;
        while x < (1u64 << 62) {
            for probe in [x, x + x / 3, x + x / 2, x + (x / 10) * 7] {
                if probe == 0 {
                    continue;
                }
                let exact = ((probe as f64) / 65_536.0).log2() * 65_536.0;
                let got = log2_fixed(probe);
                assert!((got as f64) <= exact + 1e-6, "{probe}: {got} > {exact}");
                assert!((got as f64) >= exact - 2.0, "{probe}: {got} << {exact}");
            }
            x = x.saturating_mul(3);
        }
    }

    #[test]
    fn monotonic_non_decreasing() {
        let mut prev = log2_fixed(1);
        for x in (1..200_000u64).step_by(7) {
            let v = log2_fixed(x);
            assert!(v >= prev, "{x}");
            prev = v;
        }
    }
}
