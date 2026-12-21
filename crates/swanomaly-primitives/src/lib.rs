//! # swanomaly-primitives
//!
//! Shared foundations of Swanomaly (§23.1): tagged BLAKE3 hashes and domain tags (B.1, B.2),
//! Merkle trees, Bech32m addresses (§6.3), the parameter reference (Appendix A), domain families
//! and table ids (§10, B.1), and the normative Borsh schemas of Appendix B.
//!
//! This crate is `no_std` + `alloc` so that reference simulators and ZK guests can use it.
//! It never uses floating point.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod address;
pub mod block;
pub mod catalog;
pub mod error;
pub mod family;
pub mod hash;
pub mod merkle;
pub mod params;
pub mod state;
pub mod tags;
pub mod transaction;

pub use address::{Address, Network};
pub use error::PrimitivesError;
pub use family::{CostClass, Family, TableCode, WaxGroup};
pub use hash::{Hash, ZERO_HASH, hash_borsh, tagged_hash, tagged_hash_parts};

#[cfg(test)]
mod schema_tests {
    //! Layout checks for the Appendix B schemas.

    use super::*;
    use crate::block::*;
    use crate::state::*;
    use crate::transaction::*;
    use alloc::vec;

    fn sample_template() -> Template {
        Template {
            version: 1,
            chain_id: 3,
            height: 42,
            prev_hash: [1; 32],
            timestamp: 1_800_000_000,
            table_id: 1011,
            table_version: 1,
            difficulty_bits: 20 * params::BIT_UNIT,
            rarity_bits: 15 * params::BIT_UNIT,
            flags: 0,
            tx_root: [2; 32],
            share_root: [3; 32],
            state_root: [4; 32],
            miner: Address::from_ed25519_public_key(&[5; 32]),
        }
    }

    #[test]
    fn template_is_header_prefix() {
        let t = sample_template();
        let header = t.clone().into_header([6; 32], [7; 32]);
        let t_bytes = hash::encode(&t).unwrap();
        let h_bytes = hash::encode(&header).unwrap();
        assert_eq!(&h_bytes[..t_bytes.len()], t_bytes.as_slice());
        assert_eq!(h_bytes.len(), t_bytes.len() + 32 + 32);
        assert_eq!(header.template(), t);
    }

    #[test]
    fn header_and_template_sizes() {
        // 4+4+8+32+8+4+4+8+8+4+32+32+32+21 = 201 bytes of template
        let t = sample_template();
        assert_eq!(hash::encode(&t).unwrap().len(), 201);
        // + trace digest 32 + nonce 32
        assert_eq!(hash::encode(&t.into_header([0; 32], [0; 32])).unwrap().len(), 265);
    }

    #[test]
    fn block_and_template_hashes_are_domain_separated() {
        let t = sample_template();
        let header = t.clone().into_header([0; 32], [0; 32]);
        assert_ne!(t.hash().unwrap(), header.hash().unwrap());
    }

    #[test]
    fn tx_kind_tags_follow_spec_order() {
        let to = Address::from_ed25519_public_key(&[1; 32]);
        let kinds = [
            TxKind::Transfer { to, amount: 1, memo: vec![] },
            TxKind::MultisigCreate { policy: MultisigPolicy { threshold: 1, keys: vec![], required: vec![] } },
            TxKind::MultisigUpdate { policy: MultisigPolicy { threshold: 1, keys: vec![], required: vec![] } },
            TxKind::SponsorTable { table_id: 1001, amount: 1, duration_blocks: 720 },
            TxKind::RegistryUpdate { action: RegistryAction::Retire { table_id: 1001 } },
        ];
        for (i, k) in kinds.iter().enumerate() {
            assert_eq!(usize::from(hash::encode(k).unwrap()[0]), i);
        }
    }

    /// ADR 0143: the bounty kinds (tags 5 and 6, the last two) are gone and no longer decode; the state kind numbers of
    /// the survivors did not move (number 9 stays reserved).
    #[test]
    fn removed_tx_kinds_do_not_decode_and_state_kind_numbers_are_fixed() {
        for tag in 5u8..=255 {
            let mut bytes = vec![tag];
            bytes.extend_from_slice(&[0; 200]);
            assert!(borsh::from_slice::<TxKind>(&bytes).is_err(), "tag {tag}");
        }
        let numbers = [
            (StateKind::Account, 0u8),
            (StateKind::Table, 1),
            (StateKind::Sponsorship, 2),
            (StateKind::DifficultyAnchor, 5),
            (StateKind::ChainTotals, 6),
            (StateKind::Schedule, 7),
            (StateKind::Maturing, 8),
            (StateKind::FounderVesting, 10),
            (StateKind::TestnetParticipant, 11),
            (StateKind::Tokenomics, 12),
            (StateKind::Model, 13),
            (StateKind::Heldout, 14),
            (StateKind::TrainingParams, 15),
            (StateKind::Dataset, 16),
            (StateKind::FounderPayout, 17),
        ];
        for (kind, n) in numbers {
            assert_eq!(kind as u8, n, "{kind:?}");
        }
    }

    #[test]
    fn round_trip_signed_transaction() {
        let tx = SignedTransaction {
            tx: Transaction {
                chain_id: 1,
                sender: Address::from_ed25519_public_key(&[1; 32]),
                nonce: 9,
                fee: 1_000,
                kind: TxKind::Transfer { to: Address::from_ed25519_public_key(&[2; 32]), amount: 5, memo: vec![1, 2] },
            },
            signatures: vec![KeySignature::ed25519(0, [3; 32], [4; 64])],
        };
        let bytes = hash::encode(&tx).unwrap();
        let back: SignedTransaction = borsh::from_slice(&bytes).unwrap();
        assert_eq!(back, tx);
    }

    #[test]
    fn state_keys_are_distinct_per_kind() {
        assert_ne!(state_key(StateKind::Account, &[0; 4]), state_key(StateKind::Table, &[0; 4]));
    }

    #[test]
    fn share_root_matches_manual_merkle() {
        let leaf = ShareLeaf { template: sample_template(), nonce: [3; 32], trace_digest: [2; 32], ticket: [5; 32] };
        let root = share_root(std::slice::from_ref(&leaf)).unwrap();
        assert_eq!(root, merkle::leaf_hash(&hash::encode(&leaf).unwrap()));
        assert_eq!(share_root(&[]).unwrap(), ZERO_HASH);
    }
}
