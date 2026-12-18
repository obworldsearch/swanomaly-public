//! Errors of the primitives crate.

/// Errors returned by primitive encodings.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrimitivesError {
    /// Borsh encoding failed (a length exceeded `u32::MAX`).
    #[error("borsh encoding failed")]
    Encoding,
    /// The Bech32m string is malformed or its checksum is wrong.
    #[error("invalid bech32m address")]
    InvalidBech32,
    /// The address human-readable part does not belong to the expected network.
    #[error("address prefix does not match the network")]
    WrongNetwork,
    /// The address payload has the wrong length or version byte.
    #[error("invalid address payload")]
    InvalidAddressPayload,
    /// The table code is not of the form `FAM-NN` with a known family.
    #[error("invalid table code")]
    InvalidTableCode,
    /// A Merkle proof does not match the tree shape.
    #[error("invalid merkle proof")]
    InvalidMerkleProof,
}
