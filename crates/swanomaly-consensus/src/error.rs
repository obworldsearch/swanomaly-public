//! Consensus errors.

/// Reasons a consensus rule rejects an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConsensusError {
    /// No Active table has a positive weight.
    #[error("no drawable table")]
    NoDrawableTable,
    /// Two registry entries share a table id.
    #[error("duplicate table id in the registry snapshot")]
    DuplicateTable,
    /// Weights overflow `u64`.
    #[error("weight overflow")]
    WeightOverflow,
    /// `SponsorTable` transaction is malformed (duration or zero weight).
    #[error("invalid sponsorship")]
    InvalidSponsorship,
    /// `SponsorTable` transaction breaches the 10% per-table cap.
    #[error("sponsorship breaches the per-table cap")]
    SponsorCapTable,
    /// `SponsorTable` transaction breaches the 40% total cap.
    #[error("sponsorship breaches the total cap")]
    SponsorCapTotal,
    /// Timestamp not above the median time past.
    #[error("timestamp not above median time past")]
    TimestampTooOld,
    /// Timestamp more than 900 s ahead of the node clock.
    #[error("timestamp too far ahead")]
    TimestampTooFarAhead,
    /// More than 512 paid shares.
    #[error("too many paid shares")]
    TooManyShares,
    /// A registry entry breaks a structural rule (B.4, ADR 0010).
    #[error("invalid table registry entry")]
    InvalidTableEntry,
    /// Paid shares not strictly sorted by (ticket, miner).
    #[error("paid shares not sorted")]
    SharesNotSorted,
}
