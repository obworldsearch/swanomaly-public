//! Fixed-point complex FFT for pseudo-spectral table simulators (OCE-01, ATM-06).
//!
//! Radix-2 decimation in time with a frozen twiddle table (`sin_cos` of `swanomaly-fixmath`, so every
//! machine builds the same table) and a fixed butterfly order: bit-identical on every platform.
//! Q32.32 complex numbers. The transforms are unnormalised in both directions (the caller divides
//! by `N` where the convention needs it): `forward` computes Σ x_j e^(−2πi jk/N), `inverse` the
//! conjugate sum.

use swanomaly_fixmath::Fx64;
use swanomaly_fixmath::trans::sin_cos;

/// A complex number in Q32.32.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cx {
    /// Real part.
    pub re: Fx64,
    /// Imaginary part.
    pub im: Fx64,
}

#[allow(clippy::should_implement_trait, reason = "same method names as Fx64, the fixed-point style of the workspace")]
impl Cx {
    /// Zero.
    pub const ZERO: Cx = Cx { re: Fx64::ZERO, im: Fx64::ZERO };

    /// `re + i im`.
    #[must_use]
    pub const fn new(re: Fx64, im: Fx64) -> Cx {
        Cx { re, im }
    }

    /// Sum.
    #[must_use]
    pub fn add(self, o: Cx) -> Cx {
        Cx { re: self.re.add(o.re), im: self.im.add(o.im) }
    }

    /// Difference.
    #[must_use]
    pub fn sub(self, o: Cx) -> Cx {
        Cx { re: self.re.sub(o.re), im: self.im.sub(o.im) }
    }

    /// Product.
    #[must_use]
    pub fn mul(self, o: Cx) -> Cx {
        Cx { re: self.re.mul(o.re).sub(self.im.mul(o.im)), im: self.re.mul(o.im).add(self.im.mul(o.re)) }
    }

    /// Product with a real factor.
    #[must_use]
    pub fn scale(self, k: Fx64) -> Cx {
        Cx { re: self.re.mul(k), im: self.im.mul(k) }
    }

    /// Division by a small integer.
    #[must_use]
    pub fn div_int(self, n: i64) -> Cx {
        Cx { re: self.re.div_int(n), im: self.im.div_int(n) }
    }

    /// Complex conjugate.
    #[must_use]
    pub fn conj(self) -> Cx {
        Cx { re: self.re, im: self.im.neg() }
    }

    /// `|z|²`.
    #[must_use]
    pub fn norm_sq(self) -> Fx64 {
        self.re.mul(self.re).add(self.im.mul(self.im))
    }

    /// `e^(iθ)` for a real angle θ.
    #[must_use]
    pub fn unit(theta: Fx64) -> Cx {
        let (s, c) = sin_cos(theta);
        Cx { re: c, im: s }
    }
}

/// An `N`-point transform (`N` a power of two, at least 2).
#[derive(Debug, Clone)]
pub struct Fft<const N: usize> {
    twiddle: [Cx; N],
}

impl<const N: usize> Default for Fft<N> {
    fn default() -> Self {
        Fft::new()
    }
}

impl<const N: usize> Fft<N> {
    /// Builds the twiddle table `e^(−2πi k/N)` for `k < N/2`.
    ///
    /// # Panics
    /// If `N` is not a power of two of at least 2 (a compile-time choice of the caller).
    #[must_use]
    pub fn new() -> Fft<N> {
        assert!(N >= 2 && N.is_power_of_two(), "the FFT length is a power of two");
        let mut twiddle = [Cx::ZERO; N];
        let n = i64::try_from(N).unwrap_or(i64::MAX);
        for (k, w) in twiddle.iter_mut().enumerate().take(N / 2) {
            let angle = Fx64::TWO_PI.mul_int(i64::try_from(k).unwrap_or(0)).div_int(n);
            *w = Cx::unit(angle).conj();
        }
        Fft { twiddle }
    }

    fn run(&self, x: &mut [Cx; N], inverse: bool) {
        // Bit-reversal permutation.
        let bits = N.trailing_zeros();
        for i in 0..N {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if j > i {
                x.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= N {
            let step = N / len;
            let mut start = 0;
            while start < N {
                for k in 0..len / 2 {
                    let w = if inverse { self.twiddle[k * step].conj() } else { self.twiddle[k * step] };
                    let a = x[start + k];
                    let b = x[start + k + len / 2].mul(w);
                    x[start + k] = a.add(b);
                    x[start + k + len / 2] = a.sub(b);
                }
                start += len;
            }
            len *= 2;
        }
    }

    /// `X_k = Σ_j x_j e^(−2πi jk/N)`.
    pub fn forward(&self, x: &mut [Cx; N]) {
        self.run(x, false);
    }

    /// `x_j = Σ_k X_k e^(+2πi jk/N)` (not divided by `N`).
    pub fn inverse(&self, x: &mut [Cx; N]) {
        self.run(x, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp<const N: usize>() -> [Cx; N] {
        let mut x = [Cx::ZERO; N];
        for (j, v) in x.iter_mut().enumerate() {
            let t = i64::try_from(j).unwrap();
            *v = Cx::new(Fx64::from_ratio(t * 3 % 7 - 3, 10), Fx64::from_ratio(t * 5 % 11 - 5, 10));
        }
        x
    }

    #[test]
    fn forward_matches_the_direct_sum_and_inverse_undoes_it() {
        const N: usize = 16;
        let fft = Fft::<N>::new();
        let x = ramp::<N>();
        let mut y = x;
        fft.forward(&mut y);
        let n = i64::try_from(N).unwrap();
        for (k, yk) in y.iter().enumerate() {
            let mut acc = Cx::ZERO;
            for (j, xj) in x.iter().enumerate() {
                let angle = Fx64::TWO_PI.mul_int(i64::try_from(j * k % N).unwrap()).div_int(n);
                acc = acc.add(xj.mul(Cx::unit(angle).conj()));
            }
            assert!(acc.sub(*yk).norm_sq().raw() < 1 << 12, "bin {k}");
        }
        fft.inverse(&mut y);
        for (a, b) in x.iter().zip(&y) {
            assert!(a.sub(b.div_int(n)).norm_sq().raw() < 1 << 12);
        }
    }
}
