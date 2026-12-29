//! # swanomaly-pool
//!
//! The reference mining pool of Swanomaly (`docs/POOL-OPERATORS.md`, an internal working paper section 5.1). The chain has no notion of a
//! pool: a pool is an operator whose own address is the miner address of every template it hands out, so every block and every paid share
//! its miners find pays the pool, and the pool pays its members off the chain, by its own books. Nothing here changes what the chain pays.
//!
//! * [`server`]: a gRPC proxy in front of one node. It serves the miner-facing subset of the node service plus the pool-only `Pool` service
//!   (`SubmitPoolShare`, `GetPoolInfo`). It takes one shared work stream from the node for the pool address and fans it out to the workers.
//! * [`rule`]: what a pool share is and how the pool verifies one (it replays the attempt, as a node does for a network share).
//! * [`split`]: the accounting rule, pure functions with tests: proportional per round, fee cap, remainders.
//! * [`ledger`]: append-only JSON-lines files (the pool shares, and the money entries), with `fsync`.
//! * [`settle`]: reads the pool address's credits from the node and books them.
//! * [`payout`]: builds, signs and sends the `Transfer` transactions that pay the workers.
//!
//! The scheme is named **proportional per round** and has the weaknesses of every proportional scheme (see [`split`]): it is a reference
//! implementation, not a claim that this is the best way to share rewards.

pub mod gate;
pub mod keyfile;
pub mod ledger;
pub mod payout;
pub mod rule;
pub mod server;
pub mod settle;
pub mod split;

/// Name of the header a worker puts on every call to say which payout address it is.
pub const WORKER_HEADER: &str = "x-swanomaly-worker";

/// Default `pool_share_bits`: a pool share is 2^(2 + 10) = 4,096 times easier than a block, so 64 times more frequent than a network share
/// in the open lottery. A pool that holds the whole network replays about 34 shares a second.
pub const DEFAULT_POOL_SHARE_BITS: u32 = 10;
