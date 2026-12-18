//! Binary BLAKE3 Merkle trees (§6.2, Appendix B.1).
//!
//! - leaf = H("swanomaly/v1/merkle", 0x00 ‖ leaf bytes)
//! - node = H("swanomaly/v1/merkle", 0x01 ‖ left ‖ right)
//! - an odd node at the end of a level is promoted unchanged
//! - the empty root is 32 zero bytes

use alloc::vec::Vec;

use crate::error::PrimitivesError;
use crate::hash::{Hash, ZERO_HASH, tagged_hash_parts};
use crate::tags;

const LEAF_PREFIX: [u8; 1] = [0x00];
const NODE_PREFIX: [u8; 1] = [0x01];

/// Hash of one leaf.
#[must_use]
pub fn leaf_hash(leaf: &[u8]) -> Hash {
    tagged_hash_parts(tags::MERKLE, &[&LEAF_PREFIX, leaf])
}

/// Hash of an inner node.
#[must_use]
pub fn node_hash(left: &Hash, right: &Hash) -> Hash {
    tagged_hash_parts(tags::MERKLE, &[&NODE_PREFIX, left, right])
}

fn next_level(level: &[Hash]) -> Vec<Hash> {
    level
        .chunks(2)
        .map(|pair| match pair {
            [left, right] => node_hash(left, right),
            [single] => *single,
            _ => ZERO_HASH,
        })
        .collect()
}

/// Root over already-hashed leaves.
#[must_use]
pub fn root_from_leaf_hashes(leaf_hashes: &[Hash]) -> Hash {
    match leaf_hashes {
        [] => ZERO_HASH,
        [only] => *only,
        _ => {
            let mut level = next_level(leaf_hashes);
            while level.len() > 1 {
                level = next_level(&level);
            }
            level.first().copied().unwrap_or(ZERO_HASH)
        }
    }
}

/// Root over raw leaves.
#[must_use]
pub fn merkle_root<L: AsRef<[u8]>>(leaves: &[L]) -> Hash {
    let hashes: Vec<Hash> = leaves.iter().map(|l| leaf_hash(l.as_ref())).collect();
    root_from_leaf_hashes(&hashes)
}

/// Inclusion proof for one leaf. Siblings are listed bottom-up; levels where the node is
/// promoted contribute no sibling.
#[derive(Debug, Clone, PartialEq, Eq, borsh::BorshSerialize, borsh::BorshDeserialize)]
pub struct MerkleProof {
    /// Position of the leaf.
    pub index: u32,
    /// Number of leaves in the tree.
    pub leaf_count: u32,
    /// Sibling hashes from the leaf level up.
    pub siblings: Vec<Hash>,
}

/// Builds the inclusion proof of leaf `index`.
pub fn prove(leaf_hashes: &[Hash], index: usize) -> Result<MerkleProof, PrimitivesError> {
    if index >= leaf_hashes.len() {
        return Err(PrimitivesError::InvalidMerkleProof);
    }
    let leaf_count = u32::try_from(leaf_hashes.len()).map_err(|_| PrimitivesError::InvalidMerkleProof)?;
    let mut siblings = Vec::new();
    let mut level: Vec<Hash> = leaf_hashes.to_vec();
    let mut pos = index;
    while level.len() > 1 {
        let sibling = pos ^ 1;
        if let Some(h) = level.get(sibling) {
            siblings.push(*h);
        }
        level = next_level(&level);
        pos /= 2;
    }
    Ok(MerkleProof {
        index: u32::try_from(index).map_err(|_| PrimitivesError::InvalidMerkleProof)?,
        leaf_count,
        siblings,
    })
}

/// Verifies that `leaf_hash` is at `proof.index` in a tree with root `root`.
#[must_use]
pub fn verify(root: &Hash, leaf: &Hash, proof: &MerkleProof) -> bool {
    if proof.index >= proof.leaf_count {
        return false;
    }
    let mut acc = *leaf;
    let mut pos = proof.index as usize;
    let mut width = proof.leaf_count as usize;
    let mut siblings = proof.siblings.iter();
    while width > 1 {
        let sibling = pos ^ 1;
        if sibling < width {
            let Some(s) = siblings.next() else {
                return false;
            };
            acc = if pos.is_multiple_of(2) { node_hash(&acc, s) } else { node_hash(s, &acc) };
        }
        pos /= 2;
        width = width.div_ceil(2);
    }
    siblings.next().is_none() && &acc == root
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn empty_root_is_zero() {
        let leaves: [&[u8]; 0] = [];
        assert_eq!(merkle_root(&leaves), ZERO_HASH);
    }

    #[test]
    fn single_leaf_root_is_leaf_hash() {
        assert_eq!(merkle_root(&[b"a"]), leaf_hash(b"a"));
    }

    #[test]
    fn three_leaves_promote_the_odd_one() {
        let (a, b, c) = (leaf_hash(b"a"), leaf_hash(b"b"), leaf_hash(b"c"));
        let expected = node_hash(&node_hash(&a, &b), &c);
        assert_eq!(merkle_root(&[b"a", b"b", b"c"]), expected);
    }

    #[test]
    fn leaf_and_node_are_domain_separated() {
        let a = leaf_hash(b"a");
        let b = leaf_hash(b"b");
        let mut concat = alloc::vec::Vec::new();
        concat.extend_from_slice(&a);
        concat.extend_from_slice(&b);
        assert_ne!(leaf_hash(&concat), node_hash(&a, &b));
    }

    proptest! {
        #[test]
        fn every_proof_verifies(n in 1usize..80, seed in any::<u64>()) {
            let leaves: Vec<Hash> = (0..n).map(|i| leaf_hash(&(seed ^ i as u64).to_le_bytes())).collect();
            let root = root_from_leaf_hashes(&leaves);
            for (i, leaf) in leaves.iter().enumerate() {
                let proof = prove(&leaves, i).unwrap();
                prop_assert!(verify(&root, leaf, &proof));
                let mut wrong = *leaf;
                wrong[0] ^= 1;
                prop_assert!(!verify(&root, &wrong, &proof));
            }
        }

        #[test]
        fn proof_for_other_index_fails(n in 2usize..40) {
            let leaves: Vec<Hash> = (0..n).map(|i| leaf_hash(&(i as u64).to_le_bytes())).collect();
            let root = root_from_leaf_hashes(&leaves);
            let mut proof = prove(&leaves, 0).unwrap();
            proof.index = 1;
            prop_assert!(!verify(&root, &leaves[0], &proof));
        }
    }
}
