//! Errors of the cryptography crate. Messages never contain secret material.

/// Cryptographic failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CryptoError {
    /// Public key encoding is non-canonical, small-order or not on the curve.
    #[error("invalid public key")]
    InvalidPublicKey,
    /// Signature does not verify.
    #[error("invalid signature")]
    InvalidSignature,
    /// A curve point is malformed or the identity.
    #[error("invalid curve point")]
    InvalidPoint,
    /// Authenticated decryption failed (tampered, wrong key or wrong context).
    #[error("decryption failed")]
    Decryption,
    /// Envelope structure or plaintext is malformed.
    #[error("malformed envelope")]
    MalformedEnvelope,
    /// Envelope belongs to another sealing epoch.
    #[error("wrong sealing epoch")]
    WrongEpoch,
    /// Plaintext does not match the expected template.
    #[error("envelope does not match its template")]
    TemplateMismatch,
    /// Fewer shares than the threshold.
    #[error("not enough shares")]
    NotEnoughShares,
    /// Two shares carry the same index, or an index is zero or out of range.
    #[error("duplicate or invalid share index")]
    InvalidShareIndex,
    /// A partial result fails its proof of correct computation.
    #[error("invalid proof of correct computation")]
    InvalidProof,
    /// Threshold parameters are inconsistent.
    #[error("invalid threshold parameters")]
    InvalidThreshold,
    /// Key generation failed.
    #[error("key generation failed")]
    KeyGeneration,
    /// Encoding failed.
    #[error("encoding failed")]
    Encoding,
    /// A signature context string is longer than the 255 bytes FIPS 204 allows.
    #[error("signature context too long")]
    ContextTooLong,
    /// The signer failed to produce a signature.
    #[error("signing failed")]
    SigningFailed,
    /// Committee certificate signer bitmap is invalid.
    #[error("invalid signer bitmap")]
    InvalidSignerBitmap,
}
