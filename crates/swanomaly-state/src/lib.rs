//! # swanomaly-state
//!
//! Chain state of Swanomaly (§6.3, §6.18, B.6): the Jellyfish Merkle Tree that commits it,
//! accounts with multisig policies and testnet vesting, transaction execution for every kind of
//! §6.13, the block state transition with rewards, share payouts, the per-table correction and
//! scheduled registry changes, the validity checks of §6.10 in their normative order, template
//! assembly for miners, and genesis.
//!
//! Determinism (§0): no floating point, no wall clock (the node passes its clock to the one rule
//! that needs it), ordered maps only. Choices the spec leaves open are recorded in ADR 0013.

#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(test, allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::cast_possible_truncation))]

pub mod error;
pub mod exec;
pub mod genesis;
pub mod jmt;
pub mod replay;
pub mod store;
pub mod tokenomics;
pub mod train;
pub mod transition;
mod view;

#[cfg(test)]
mod council_tests;
#[cfg(test)]
mod tests;

pub use error::{BlockError, StateError, TxError};
pub use store::{ChangeSet, Overlay, StateKey, Store, Undo};
