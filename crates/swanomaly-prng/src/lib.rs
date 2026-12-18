//! # swanomaly-prng
//!
//! `ChaCha8` substreams for deterministic simulators (§6.2, §9.4):
//! key = the 32-byte attempt seed, 64-bit block counter starting at 0, 64-bit stream id per
//! substream, little-endian words.
//!
//! This is a dependency-free reference implementation that every engine (SIMD, CUDA, HIP,
//! Metal, ZK guest) mirrors bit for bit. It is a simulation PRNG, not a cipher; the attempt
//! seed already carries the secret entropy (§6.6). Tests cross-check it against the published
//! `ChaCha8` test vector and against `rand_chacha` (ADR 0008).

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
// Single-letter names follow the ChaCha and Box–Muller notation.
#![allow(clippy::many_single_char_names)]

use swanomaly_fixmath::{Fx64, trans};

const CONSTANTS: [u32; 4] = [0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574];
const ROUNDS: usize = 8;

#[inline]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

/// One `ChaCha8` block (djb layout: 64-bit counter in words 12–13, 64-bit stream in 14–15).
#[must_use]
#[allow(clippy::indexing_slicing, clippy::cast_possible_truncation)]
pub fn chacha8_block(key: &[u32; 8], counter: u64, stream: u64) -> [u32; 16] {
    let mut input = [0u32; 16];
    input[..4].copy_from_slice(&CONSTANTS);
    input[4..12].copy_from_slice(key);
    input[12] = counter as u32;
    input[13] = (counter >> 32) as u32;
    input[14] = stream as u32;
    input[15] = (stream >> 32) as u32;
    let mut s = input;
    for _ in 0..ROUNDS / 2 {
        quarter_round(&mut s, 0, 4, 8, 12);
        quarter_round(&mut s, 1, 5, 9, 13);
        quarter_round(&mut s, 2, 6, 10, 14);
        quarter_round(&mut s, 3, 7, 11, 15);
        quarter_round(&mut s, 0, 5, 10, 15);
        quarter_round(&mut s, 1, 6, 11, 12);
        quarter_round(&mut s, 2, 7, 8, 13);
        quarter_round(&mut s, 3, 4, 9, 14);
    }
    for (w, i) in s.iter_mut().zip(input.iter()) {
        *w = w.wrapping_add(*i);
    }
    s
}

/// Seed bytes to `ChaCha` key words (little-endian).
#[must_use]
pub fn key_words(seed: &[u8; 32]) -> [u32; 8] {
    let mut key = [0u32; 8];
    let (chunks, _) = seed.as_chunks::<4>();
    for (k, chunk) in key.iter_mut().zip(chunks) {
        *k = u32::from_le_bytes(*chunk);
    }
    key
}

/// A `ChaCha8` substream: one independent sequence of 32-bit words per `stream_id`.
#[derive(Clone)]
pub struct Prng {
    key: [u32; 8],
    stream: u64,
    counter: u64,
    block: [u32; 16],
    index: usize,
}

impl Prng {
    /// Substream `stream_id` of `seed`, starting at block 0 (§6.2).
    #[must_use]
    pub fn substream(seed: &[u8; 32], stream_id: u64) -> Prng {
        Prng { key: key_words(seed), stream: stream_id, counter: 0, block: [0; 16], index: 16 }
    }

    /// Next 32-bit word.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= 16 {
            self.block = chacha8_block(&self.key, self.counter, self.stream);
            self.counter = self.counter.wrapping_add(1);
            self.index = 0;
        }
        let w = self.block.get(self.index).copied().unwrap_or(0);
        self.index += 1;
        w
    }

    /// Next 64-bit value: low word first, then high word (little-endian).
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let lo = u64::from(self.next_u32());
        let hi = u64::from(self.next_u32());
        lo | (hi << 32)
    }

    /// Uniform in [0, 1): `w / 2^32`.
    #[inline]
    pub fn unit_closed_open(&mut self) -> Fx64 {
        Fx64::from_raw(i64::from(self.next_u32()))
    }

    /// Uniform in (0, 1]: `(w + 1) / 2^32` (Appendix C.4, u1).
    #[inline]
    pub fn unit_open_closed(&mut self) -> Fx64 {
        Fx64::from_raw(i64::from(self.next_u32()) + 1)
    }

    /// Uniform in [−1, 1): `(w − 2^31) / 2^31`.
    #[inline]
    pub fn uniform_symmetric(&mut self) -> Fx64 {
        Fx64::from_raw((i64::from(self.next_u32()) - (1 << 31)) << 1)
    }

    /// Uniform integer in `[0, n)` by rejection sampling over 32-bit words. `n` must be
    /// positive; `n == 0` returns 0.
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let zone = u32::MAX - (u32::MAX - n + 1) % n; // largest accepted value
        loop {
            let w = self.next_u32();
            if w <= zone {
                return w % n;
            }
        }
    }

    /// A pair of standard normal draws by Box–Muller (Appendix C.4):
    /// u1 = (w1 + 1) / 2^32 ∈ (0, 1], u2 = w2 / 2^32 ∈ [0, 1), r = sqrt(−2 ln u1),
    /// θ = 2π u2, returns (r cos θ, r sin θ).
    pub fn standard_normal_pair(&mut self) -> (Fx64, Fx64) {
        let u1 = self.unit_open_closed();
        let u2 = self.unit_closed_open();
        let r = trans::sqrt(trans::ln(u1).mul_int(-2));
        let theta = Fx64::TWO_PI.mul(u2);
        let (s, c) = trans::sin_cos(theta);
        (r.mul(c), r.mul(s))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use rand_chacha::ChaCha8Rng;
    use rand_core::{Rng, SeedableRng};
    use std::vec::Vec;

    #[test]
    fn published_zero_key_vector() {
        // ChaCha with 8 rounds, all-zero 256-bit key and 64-bit nonce, block 0
        // (draft-strombergson-chacha-test-vectors, TC1).
        let block = chacha8_block(&[0; 8], 0, 0);
        let bytes: Vec<u8> = block.iter().flat_map(|w| w.to_le_bytes()).collect();
        assert_eq!(
            hex::encode(bytes),
            "3e00ef2f895f40d67f5bb8e81f09a5a12c840ec3ce9a7f3b181be188ef711a1e\
             984ce172b9216f419f445367456d5619314a42a3da86b001387bfdb80e0cfe42"
        );
    }

    #[test]
    fn matches_rand_chacha_on_every_substream() {
        for (seed_byte, stream) in [(0u8, 0u64), (7, 1), (0xAB, 16), (0x5C, 24), (0xFF, u64::MAX)] {
            let seed = [seed_byte; 32];
            let mut ours = Prng::substream(&seed, stream);
            let mut reference = ChaCha8Rng::from_seed(seed);
            reference.set_stream(stream);
            for i in 0..1_000 {
                assert_eq!(ours.next_u32(), reference.next_u32(), "stream {stream}, word {i}");
            }
        }
    }

    #[test]
    fn substreams_are_independent() {
        let seed = [3u8; 32];
        let mut a = Prng::substream(&seed, 0);
        let mut b = Prng::substream(&seed, 1);
        let wa: Vec<u32> = (0..64).map(|_| a.next_u32()).collect();
        let wb: Vec<u32> = (0..64).map(|_| b.next_u32()).collect();
        assert_ne!(wa, wb);
    }

    #[test]
    fn ranges() {
        let mut p = Prng::substream(&[9; 32], 0);
        for _ in 0..10_000 {
            let s = p.uniform_symmetric();
            assert!(s >= -Fx64::ONE && s < Fx64::ONE);
            let u = p.unit_open_closed();
            assert!(u > Fx64::ZERO && u <= Fx64::ONE);
            let v = p.unit_closed_open();
            assert!(v >= Fx64::ZERO && v < Fx64::ONE);
            assert!(p.below(10) < 10);
        }
    }

    #[test]
    #[allow(clippy::cast_precision_loss, clippy::float_arithmetic)]
    fn box_muller_moments() {
        let mut p = Prng::substream(&[1; 32], 1);
        let n = 20_000;
        let (mut sum, mut sum_sq) = (0f64, 0f64);
        for _ in 0..n / 2 {
            let (a, b) = p.standard_normal_pair();
            for v in [a, b] {
                let x = v.raw() as f64 / 4_294_967_296.0;
                sum += x;
                sum_sq += x * x;
            }
        }
        let mean = sum / f64::from(n);
        let var = sum_sq / f64::from(n) - mean * mean;
        assert!(mean.abs() < 0.03, "mean {mean}");
        assert!((var - 1.0).abs() < 0.05, "variance {var}");
    }

    #[test]
    fn box_muller_extreme_words_stay_bounded() {
        // u1 = 2^-32 gives the largest radius: sqrt(64 ln 2) ≈ 6.66.
        let r = trans::sqrt(trans::ln(Fx64::from_raw(1)).mul_int(-2));
        assert!(r < Fx64::from_int(7) && r > Fx64::from_int(6));
        let r1 = trans::sqrt(trans::ln(Fx64::ONE).mul_int(-2));
        assert_eq!(r1, Fx64::ZERO);
    }
}
