//! Tagged BLAKE3 hashing (§6.2, Appendix B.1).

use borsh::BorshSerialize;

use crate::error::PrimitivesError;

/// A 32-byte BLAKE3 output.
pub type Hash = [u8; 32];

/// The all-zero hash, used as the empty Merkle root (B.1).
pub const ZERO_HASH: Hash = [0u8; 32];

/// `H(tag, data) = BLAKE3 derive_key(context = tag, key_material = data)` (B.1).
#[must_use]
pub fn tagged_hash(tag: &str, data: &[u8]) -> Hash {
    blake3::derive_key(tag, data)
}

/// `H(tag, part_0 ‖ part_1 ‖ …)` without allocating the concatenation.
#[must_use]
pub fn tagged_hash_parts(tag: &str, parts: &[&[u8]]) -> Hash {
    let mut hasher = blake3::Hasher::new_derive_key(tag);
    for part in parts {
        hasher.update(part);
    }
    *hasher.finalize().as_bytes()
}

/// Extendable output of `derive_key(tag)` over `parts`. The first 32 bytes equal
/// [`tagged_hash_parts`]; later bytes extend it (used by the table draw, ADR 0006).
#[must_use]
pub fn tagged_xof(tag: &str, parts: &[&[u8]]) -> blake3::OutputReader {
    let mut hasher = blake3::Hasher::new_derive_key(tag);
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize_xof()
}

/// A Borsh writer that streams bytes into a BLAKE3 hasher, so large structures are hashed
/// without an intermediate buffer.
struct HashWriter(blake3::Hasher);

impl borsh::io::Write for HashWriter {
    fn write(&mut self, buf: &[u8]) -> borsh::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> borsh::io::Result<()> {
        Ok(())
    }
}

/// `H(tag, borsh(value))`.
pub fn hash_borsh<T: BorshSerialize + ?Sized>(tag: &str, value: &T) -> Result<Hash, PrimitivesError> {
    let mut writer = HashWriter(blake3::Hasher::new_derive_key(tag));
    value.serialize(&mut writer).map_err(|_| PrimitivesError::Encoding)?;
    Ok(*writer.0.finalize().as_bytes())
}

/// `borsh(value)` as bytes.
pub fn encode<T: BorshSerialize + ?Sized>(value: &T) -> Result<alloc::vec::Vec<u8>, PrimitivesError> {
    let mut out = alloc::vec::Vec::new();
    value.serialize(&mut out).map_err(|_| PrimitivesError::Encoding)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seal seed of §16.8, shared with `@swanomaly/seal` (packages/seal/test): the same tagged hash.
    #[test]
    fn seal_seed_vector() {
        let seed = tagged_hash("swanomaly/v1/seal", &[0x11; 32]);
        assert_eq!(hex::encode(seed), SEAL_SEED_0X11);
    }

    const SEAL_SEED_0X11: &str = "81af40b24bbb0350e42c20ffd690f9d0847a2c4c64bd2a51a9b8f4900000cb2c";

    #[test]
    fn tagged_hash_is_derive_key() {
        let a = tagged_hash("swanomaly/v1/block", b"abc");
        let b = blake3::derive_key("swanomaly/v1/block", b"abc");
        assert_eq!(a, b);
    }

    #[test]
    fn parts_equal_concatenation() {
        let joined = tagged_hash("swanomaly/v1/seed", b"helloworld");
        let parts = tagged_hash_parts("swanomaly/v1/seed", &[b"hello", b"world"]);
        assert_eq!(joined, parts);
    }

    #[test]
    fn domain_separation_changes_output() {
        assert_ne!(tagged_hash("swanomaly/v1/block", b"x"), tagged_hash("swanomaly/v1/template", b"x"));
    }

    #[test]
    fn xof_prefix_equals_hash() {
        let mut reader = tagged_xof("swanomaly/v1/beacon", &[b"abc"]);
        let mut first = [0u8; 32];
        reader.fill(&mut first);
        assert_eq!(first, tagged_hash("swanomaly/v1/beacon", b"abc"));
    }

    #[test]
    fn hash_borsh_streams_like_encode() {
        let value: (u32, [u8; 3], alloc::vec::Vec<u8>) = (7, [1, 2, 3], alloc::vec![9; 70]);
        let bytes = encode(&value).unwrap();
        assert_eq!(hash_borsh("swanomaly/v1/tx", &value).unwrap(), tagged_hash("swanomaly/v1/tx", &bytes));
    }
}
