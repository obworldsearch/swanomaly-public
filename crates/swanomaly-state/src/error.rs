//! Errors of the state crate.

use swanomaly_consensus::ConsensusError;
use swanomaly_crypto::CryptoError;
use swanomaly_primitives::PrimitivesError;

/// Storage and tree failures. These are node faults, never a verdict on a transaction.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StateError {
    /// A tree node referenced by its parent is missing from the node store.
    #[error("missing tree node")]
    MissingNode,
    /// The requested tree version does not exist or has been pruned.
    #[error("unknown tree version")]
    UnknownVersion,
    /// A new tree version must be greater than the previous one.
    #[error("tree versions must increase")]
    VersionNotIncreasing,
    /// A stored value does not decode.
    #[error("corrupt state value")]
    Corrupt,
    /// Encoding failed.
    #[error("encoding failed")]
    Encoding,
}

impl From<PrimitivesError> for StateError {
    fn from(_: PrimitivesError) -> Self {
        StateError::Encoding
    }
}

/// Reasons a transaction is invalid (§6.10 step 5, §6.13). A block containing one is invalid.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TxError {
    /// Wrong chain id.
    #[error("wrong chain id")]
    WrongChain,
    /// Fee below serialised size × `BASE_FEE_PER_BYTE`.
    #[error("fee below the minimum")]
    FeeTooLow,
    /// Nonce differs from the account nonce.
    #[error("bad nonce")]
    BadNonce,
    /// Amount plus fee exceeds the spendable balance.
    #[error("insufficient spendable balance")]
    InsufficientFunds,
    /// Signatures do not authorise the sender.
    #[error("unauthorised")]
    Unauthorised,
    /// A signature or public key fails strict verification.
    #[error("invalid signature")]
    InvalidSignature,
    /// Memo longer than 64 bytes.
    #[error("memo too long")]
    MemoTooLong,
    /// Malformed multisig policy, or wrong current policy state for the action.
    #[error("invalid multisig policy")]
    InvalidPolicy,
    /// Only a specific protocol account may send this transaction.
    #[error("wrong sender for this transaction kind")]
    WrongSender,
    /// Unknown or inactive table.
    #[error("unknown or inactive table")]
    UnknownTable,
    /// A training-only table (base weight 0, ADR 0127) is never drawn, so it cannot be sponsored; nor can the Table Council give it a
    /// draw weight (ADR 0174).
    #[error("a training-only table cannot be sponsored or given a draw weight")]
    TrainingOnlyTable,
    /// Registry action breaks a rule (§6.16, §9.10, ADR 0010, ADR 0013).
    #[error("invalid registry action")]
    InvalidRegistryAction,
    /// Activation height earlier than the required delay.
    #[error("activation too early")]
    ActivationTooEarly,
    /// A consensus rule rejected the transaction (sponsorship caps, entry checks).
    #[error("consensus rule: {0}")]
    Consensus(ConsensusError),
    /// Arithmetic overflow (never expected under the supply cap).
    #[error("arithmetic overflow")]
    Overflow,
    /// Storage failure while executing.
    #[error("state: {0}")]
    State(StateError),
}

impl From<StateError> for TxError {
    fn from(e: StateError) -> Self {
        TxError::State(e)
    }
}

impl From<ConsensusError> for TxError {
    fn from(e: ConsensusError) -> Self {
        TxError::Consensus(e)
    }
}

impl From<PrimitivesError> for TxError {
    fn from(_: PrimitivesError) -> Self {
        TxError::State(StateError::Encoding)
    }
}

impl From<CryptoError> for TxError {
    fn from(_: CryptoError) -> Self {
        TxError::InvalidSignature
    }
}

/// Reasons a block is invalid (§6.10), in the order the checks run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BlockError {
    /// Step 1: encoding, size, version or chain id.
    #[error("bad encoding, size, version or chain id")]
    Encoding,
    /// Step 2: parent or height mismatch.
    #[error("parent or height mismatch")]
    Parent,
    /// Step 3: timestamp rules.
    #[error("timestamp: {0}")]
    Timestamp(ConsensusError),
    /// Step 4: table, version, L, b or flags differ from the computed values.
    #[error("header field `{0}` differs from the computed value")]
    Header(&'static str),
    /// Step 5: a transaction is invalid.
    #[error("transaction {index}: {error}")]
    Transaction {
        /// Position in the block.
        index: usize,
        /// Reason.
        error: TxError,
    },
    /// Step 5: `tx_root` mismatch.
    #[error("tx_root mismatch")]
    TxRoot,
    /// Step 6: share payouts invalid.
    #[error("share payouts: {0}")]
    Shares(&'static str),
    /// Step 7: `state_root` mismatch after execution.
    #[error("state_root mismatch")]
    StateRoot,
    /// Step 9: ticket above the block hash target.
    #[error("ticket above the hash target")]
    Ticket,
    /// Step 8: replaying the winning attempt disagrees with the header.
    #[error("replay of the winning attempt: {0}")]
    Replay(&'static str),
    /// Step 9: the training step of the block could not be computed or its result is malformed (ADR 0142).
    #[error("training step: {0}")]
    Train(&'static str),
    /// Storage failure while executing.
    #[error("state: {0}")]
    State(StateError),
}

impl From<StateError> for BlockError {
    fn from(e: StateError) -> Self {
        BlockError::State(e)
    }
}

impl From<PrimitivesError> for BlockError {
    fn from(_: PrimitivesError) -> Self {
        BlockError::Encoding
    }
}
