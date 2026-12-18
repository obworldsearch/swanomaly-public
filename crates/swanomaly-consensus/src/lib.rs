//! # swanomaly-consensus
//!
//! Consensus rules of the Swanomaly protocol (§6): the per-block table draw, attempt derivation and
//! the two-part lottery, Hierarchical ASERT, emission with the 20,000,000 SWNM cap, reward
//! allocation, testnet vesting, sponsorship, timestamps, share selection and fork-choice work.
//!
//! Determinism rules (§0, §9.4): no floating point, no wall-clock time except the header
//! timestamp check, no unordered map iteration, integer floor arithmetic everywhere. Every
//! function here is pure and `no_std`.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(test, allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::cast_possible_truncation))]

extern crate alloc;

pub mod difficulty;
pub mod draw;
pub mod emission;
pub mod error;
pub mod lottery;
pub mod registry;
pub mod rules;
pub mod sponsorship;

pub use error::ConsensusError;
