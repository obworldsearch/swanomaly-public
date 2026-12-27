//! Replay of an attempt by the node itself (ADR 0139, an internal working paper §3).
//!
//! The state crate holds no simulator. A node gives it an [`AttemptReplay`]: given a table, a seed and the rarity bits of the
//! round, it runs the table's reference engine and says what the attempt produced. Validity then needs no signature from anyone.

use swanomaly_primitives::hash::Hash;

/// What replaying one attempt produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replayed {
    /// Trace digest D of the attempt.
    pub trace_digest: Hash,
    /// The score reaches the block threshold: S >= Cal(b).
    pub wins_block: bool,
    /// The score reaches the share threshold: S >= Cal(b - 4 bits).
    pub wins_share: bool,
}

/// Why an attempt could not be replayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReplayError {
    /// The node has no engine for this table version.
    #[error("no engine for this table version")]
    NoEngine,
    /// The engine failed on this seed.
    #[error("the engine failed")]
    Engine,
}

/// Runs the reference engine of a table (supplied by the node).
pub trait AttemptReplay: Send + Sync {
    /// Replays the attempt with `seed` on `(table_id, table_version)` against the round's rarity bits `b`.
    fn replay(&self, table_id: u32, table_version: u32, seed: &Hash, rarity_bits: i64)
    -> Result<Replayed, ReplayError>;
}
