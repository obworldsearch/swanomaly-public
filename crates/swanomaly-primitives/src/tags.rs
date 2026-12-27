//! Domain-separation tags (Appendix B.2).
//!
//! Every hash in Swanomaly is a tagged hash `H(tag, data) = BLAKE3 derive_key(context = tag,
//! key_material = data)`. Tags are versioned `swanomaly/v1/<purpose>`. Adding a tag needs an ADR;
//! changing one is a consensus change.

/// Address payload (§6.3).
pub const ADDRESS: &str = "swanomaly/v1/address";
/// Block hash (§6.4).
pub const BLOCK: &str = "swanomaly/v1/block";
/// Draw beacon (§6.5).
pub const BEACON: &str = "swanomaly/v1/beacon";
/// Liveness fallback draw (§6.5).
pub const FALLBACK: &str = "swanomaly/v1/fallback";
/// Template hash (§6.6).
pub const TEMPLATE: &str = "swanomaly/v1/template";
/// Attempt seed (§6.6).
pub const SEED: &str = "swanomaly/v1/seed";
/// Trace digest D (§6.6).
pub const TRACE: &str = "swanomaly/v1/trace";
/// Ticket (§6.6).
pub const TICKET: &str = "swanomaly/v1/ticket";
/// Merkle leaves and nodes (B.1).
pub const MERKLE: &str = "swanomaly/v1/merkle";
/// Transaction id and signing message (B.4).
pub const TX: &str = "swanomaly/v1/tx";
/// Share commitments (B.3).
pub const SHARE_LEAF: &str = "swanomaly/v1/share-leaf";
/// Gateway receipt chain and submission signatures (B.5).
pub const RECEIPT: &str = "swanomaly/v1/receipt";
/// Audit-log hash chain (§7.6).
pub const AUDIT: &str = "swanomaly/v1/audit";
/// Jellyfish Merkle Tree keys (B.6).
pub const STATE_KEY: &str = "swanomaly/v1/state-key";
/// Opaque discovery ids (B.4).
pub const DISCOVERY_ID: &str = "swanomaly/v1/discovery-id";
/// Golden-vector seeds (Appendix C).
pub const GOLDEN: &str = "swanomaly/v1/golden";
/// Generative wax seal (interface only, §16.8).
pub const SEAL: &str = "swanomaly/v1/seal";

/// Tag added by ADR 0008 for the Chaum–Pedersen proofs of correct partial decryption in the
/// threshold ECDH of §7.5. Private-platform protocol only; never used by consensus.
pub const DLEQ: &str = "swanomaly/v1/dleq";
/// Tag added by ADR 0008 for deterministic hash-to-scalar derivations in committee tooling.
pub const SCALAR: &str = "swanomaly/v1/scalar";

/// Tag added by ADR 0134: payload of a hybrid (version 0x01) address, hash of `ed25519_key || ml_dsa_key`.
pub const ADDRESS_HYBRID: &str = "swanomaly/v1/address-hybrid";
/// Context string added by ADR 0134 for the ML-DSA-65 half of a transaction signature (FIPS 204 pure
/// external interface). Not a hash tag; used as the signature context.
pub const TX_ML_DSA_65: &str = "swanomaly/v1/tx-ml-dsa-65";

/// Tag added by ADR 0176: what a new key signs to prove it can sign, when a founder policy is replaced.
pub const KEY_ROTATION: &str = "swanomaly/v1/key-rotation";

/// Tag added by ADR 0013: hash of a state value stored in a Jellyfish Merkle Tree leaf.
pub const STATE_VALUE: &str = "swanomaly/v1/state-value";

/// Every normative tag of Appendix B.2, in the order of the specification.
pub const ALL_SPEC_TAGS: [&str; 17] = [
    ADDRESS,
    BLOCK,
    BEACON,
    FALLBACK,
    TEMPLATE,
    SEED,
    TRACE,
    TICKET,
    MERKLE,
    TX,
    SHARE_LEAF,
    RECEIPT,
    AUDIT,
    STATE_KEY,
    DISCOVERY_ID,
    GOLDEN,
    SEAL,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_versioned_and_unique() {
        let mut seen = alloc::vec::Vec::new();
        for tag in &ALL_SPEC_TAGS {
            assert!(tag.starts_with("swanomaly/v1/"), "{tag}");
            assert!(!seen.contains(tag), "duplicate tag {tag}");
            seen.push(*tag);
        }
        assert!(!seen.contains(&DLEQ));
        assert!(!seen.contains(&SCALAR));
    }
}
