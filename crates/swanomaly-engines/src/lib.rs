//! # swanomaly-engines
//!
//! Shared, table-independent simulation engines (ADR 0057) that many drafted Table Design
//! Documents reuse, so that a table simulator can be written quickly once its TDD is signed:
//!
//! - [`poisson`]: the marked-Poisson event engine of GEO-08 (arrival slots by inversion of the
//!   cumulative intensity, masked never skipped; capped Poisson counts; mark samplers), reused by
//!   AGR-06, MAT-05, SOC-05, SOC-06, LOG-02, LOG-05, URB-03, URB-05, INS-01, INS-02, INS-04 and the
//!   FIN-09 catastrophe layer.
//! - [`fibre`]: the fibre-bundle load-redistribution engine with equal load sharing (MAT-03, and
//!   the global-load-sharing check of IND-04), local load sharing on a ring (MAT-09, Kloster et al.
//!   1997) and local load sharing on a square lattice with parallel generations (IND-04).
//! - [`network`]: random graphs, union-find, the interdependent mutual-giant-component cascade
//!   (INF-08, TEL-06), the threshold cascade (FIN-04, FIN-03 option A) and the Motter–Lai load
//!   cascade (TEL-01). **Random removal only** (safety items TS2 and S6): there is no API that
//!   removes nodes by degree, load, centrality or any other ranking, and initial failures can only
//!   be drawn uniformly at random.
//! - [`rk4`]: the fixed-step RK4 integrator of ATM-11 (Appendix C.8) generalised to any state
//!   dimension, bit-exact with ATM-11 on its own system (IND-01, IND-06, AGR-03, MAT-02, SOC-07,
//!   URB-01, URB-06, LOG-05, FIN-10, INS-04).
//! - [`discrete`]: bitmaps, unbiased orders, clique counts, the difference-set (Golomb ruler and
//!   Sidon set) engine and 256-bit integers with log₂ for the MTH searches (batch 10 sheet).
//! - [`uniform`]: the 32-bit uniform sources the engines draw from (a `swanomaly-prng` substream,
//!   or one of the two robustness perturbations of the TDDs: shift modulo 1, replacement).
//! - [`trace`]: little-endian checkpoint writer and the §9.5 trace digest.
//!
//! Determinism (§9.4, ADR 0008, ADR 0019): `no_std`, fixed point ([`swanomaly_fixmath`]) and
//! integers only, randomness only from `swanomaly-prng` substreams, fixed draw counts, fixed
//! iteration orders, ties broken by the lowest index. Engines take every scientific value as an
//! input: no table parameter is built in (hard rule 3).

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![allow(clippy::doc_markdown, reason = "doc comments use the TDDs' mathematical notation")]
#![cfg_attr(test, allow(clippy::many_single_char_names, reason = "tests use the papers' notation"))]

extern crate alloc;

pub mod discrete;
pub mod eigen;
pub mod fft;
pub mod fibre;
pub mod network;
pub mod poisson;
pub mod rk4;
pub mod trace;
pub mod uniform;

/// The first descriptor dimension of every table (TDD §6): the statistic `s` centred on its
/// calibrated mean `mu` and scaled by four standard deviations `sigma`, squashed by tanh into
/// (−1, 1). One definition for all tables.
#[must_use]
pub fn magnitude(
    s: swanomaly_fixmath::Fx64,
    mu: swanomaly_fixmath::Fx64,
    sigma: swanomaly_fixmath::Fx64,
) -> swanomaly_fixmath::Fx32 {
    swanomaly_fixmath::trans::tanh(s.sub(mu).div(sigma.mul_int(4))).to_fx32()
}

/// Errors of the engines' constructors and checked operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineError {
    /// An input slice has the wrong length or an index is out of range.
    BadShape,
    /// A parameter is outside the range the engine supports (for example a negative rate).
    BadParameter,
    /// The dependency links do not form a tree of one-to-one maps.
    BadDependency,
}

impl core::fmt::Display for EngineError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            EngineError::BadShape => "input shape mismatch",
            EngineError::BadParameter => "parameter out of range",
            EngineError::BadDependency => "dependency links are not a tree of one-to-one maps",
        })
    }
}
