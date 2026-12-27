//! # swanomaly-node
//!
//! The Swanomaly full node (§5.1): `RocksDB` storage (§6.18), chain selection by cumulative work
//! with reorganisations (§6.9), the mempool (§6.14), JSON-RPC (§6.19), libp2p networking
//! (§6.17), genesis tooling (§6.21) and the local devnet (§19.1).

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::cast_possible_truncation))]

pub mod behind;
pub mod calibration;
pub mod chain;
pub mod compact;
pub mod db;
#[cfg(feature = "devnet")]
pub mod devnet;
#[cfg(not(feature = "devnet"))]
pub mod devnet {
    //! Release builds carry no devnet producer: this type cannot be built, so devnet keys are
    //! always absent and the devnet code paths never run.

    /// Devnet keys (absent from release builds).
    #[derive(Debug)]
    pub struct DevnetKeys {
        never: core::convert::Infallible,
    }

    impl DevnetKeys {
        /// Proof that no value exists.
        pub fn unreachable(&self) -> ! {
            match self.never {}
        }
    }
}
pub mod entry_list;
pub mod fast_sync;
pub mod genesis_file;
pub mod metrics;
pub mod network_defaults;
pub mod replay;
pub mod service;
mod share_gate;
pub mod snapshot;
pub mod train;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_e2e;

#[cfg(test)]
mod tests_fork_proof;

#[cfg(test)]
mod tests_side_branch;

#[cfg(test)]
#[cfg(feature = "devnet")]
mod tests_share_selection;
