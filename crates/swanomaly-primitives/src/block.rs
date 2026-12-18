//! Blocks, certificates and shares (§6.4, Appendix B.3). Normative Borsh layouts.

use alloc::vec::Vec;

use borsh::{BorshDeserialize, BorshSerialize};

use crate::address::Address;
use crate::error::PrimitivesError;
use crate::hash::{Hash, hash_borsh};
use crate::tags;
use crate::transaction::SignedTransaction;

/// Mask of the header flag bits defined by protocol version 1: none (the liveness fallback draw of the committee
/// design is gone, ADR 0139). Flags must be 0.
pub const KNOWN_FLAGS: u32 = 0;

/// Block header (B.3).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct BlockHeader {
    /// Protocol version.
    pub version: u32,
    /// Chain id (§6.1).
    pub chain_id: u32,
    /// Height.
    pub height: u64,
    /// Parent block hash.
    pub prev_hash: Hash,
    /// Unix seconds.
    pub timestamp: u64,
    /// Drawn table id.
    pub table_id: u32,
    /// Drawn table version.
    pub table_version: u32,
    /// L, bit units.
    pub difficulty_bits: i64,
    /// b, bit units, multiple of 4,096.
    pub rarity_bits: i64,
    /// Must be 0 (no flag is defined).
    pub flags: u32,
    /// Merkle root of the transactions.
    pub tx_root: Hash,
    /// Merkle root of the paid `ShareLeaf` list.
    pub share_root: Hash,
    /// State root after executing this block.
    pub state_root: Hash,
    /// Block winner (template miner address).
    pub miner: Address,
    /// Trace digest D: every node recomputes it by replaying the attempt (ADR 0139).
    pub trace_digest: Hash,
    /// Nonce of the winning attempt, in the clear: `seed = H(template_hash ‖ nonce)`.
    pub nonce: [u8; 32],
}

/// The template: the header fields fixed before mining (§6.6, B.3). Same order and types as
/// `BlockHeader` from `version` through `miner`.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Template {
    /// Protocol version.
    pub version: u32,
    /// Chain id.
    pub chain_id: u32,
    /// Height.
    pub height: u64,
    /// Parent hash.
    pub prev_hash: Hash,
    /// Unix seconds.
    pub timestamp: u64,
    /// Drawn table id.
    pub table_id: u32,
    /// Drawn table version.
    pub table_version: u32,
    /// L, bit units.
    pub difficulty_bits: i64,
    /// b, bit units.
    pub rarity_bits: i64,
    /// Flags.
    pub flags: u32,
    /// Transactions root.
    pub tx_root: Hash,
    /// Share root.
    pub share_root: Hash,
    /// State root.
    pub state_root: Hash,
    /// Miner address.
    pub miner: Address,
}

impl Template {
    /// `template_hash = H("swanomaly/v1/template", borsh(T))` (§6.6).
    pub fn hash(&self) -> Result<Hash, PrimitivesError> {
        hash_borsh(tags::TEMPLATE, self)
    }

    /// Completes the template into a header.
    #[must_use]
    pub fn into_header(self, trace_digest: Hash, nonce: [u8; 32]) -> BlockHeader {
        BlockHeader {
            version: self.version,
            chain_id: self.chain_id,
            height: self.height,
            prev_hash: self.prev_hash,
            timestamp: self.timestamp,
            table_id: self.table_id,
            table_version: self.table_version,
            difficulty_bits: self.difficulty_bits,
            rarity_bits: self.rarity_bits,
            flags: self.flags,
            tx_root: self.tx_root,
            share_root: self.share_root,
            state_root: self.state_root,
            miner: self.miner,
            trace_digest,
            nonce,
        }
    }
}

impl BlockHeader {
    /// `block_hash = H("swanomaly/v1/block", borsh(header))` (§6.4).
    pub fn hash(&self) -> Result<Hash, PrimitivesError> {
        hash_borsh(tags::BLOCK, self)
    }

    /// The template of this header.
    #[must_use]
    pub fn template(&self) -> Template {
        Template {
            version: self.version,
            chain_id: self.chain_id,
            height: self.height,
            prev_hash: self.prev_hash,
            timestamp: self.timestamp,
            table_id: self.table_id,
            table_version: self.table_version,
            difficulty_bits: self.difficulty_bits,
            rarity_bits: self.rarity_bits,
            flags: self.flags,
            tx_root: self.tx_root,
            share_root: self.share_root,
            state_root: self.state_root,
            miner: self.miner,
        }
    }

}

/// Block body (B.3).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct BlockBody {
    /// Transactions.
    pub transactions: Vec<SignedTransaction>,
    /// Paid shares of the previous round, sorted by (ticket, miner), at most `MAX_PAID_SHARES`. Every node replays
    /// each of them (ADR 0139).
    pub share_payouts: Vec<ShareLeaf>,
}

/// A full block.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Block {
    /// Header.
    pub header: BlockHeader,
    /// Body.
    pub body: BlockBody,
}

/// A paid share (B.3). Public and self-contained: any node replays the attempt from the template and the nonce, and the
/// payout address is the template's miner, so a share cannot be claimed by anyone else (ADR 0139).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct ShareLeaf {
    /// The template the attempt was made on (its miner address is the payout address).
    pub template: Template,
    /// Nonce of the attempt.
    pub nonce: [u8; 32],
    /// Trace digest D (recomputed by every node).
    pub trace_digest: Hash,
    /// Ticket.
    pub ticket: Hash,
}

impl ShareLeaf {
    /// Payout address: the miner of the template.
    #[must_use]
    pub const fn miner(&self) -> Address {
        self.template.miner
    }

    /// Ordering key for paid shares: ticket, then miner address (§6.7).
    #[must_use]
    pub fn sort_key(&self) -> (Hash, Address) {
        (self.ticket, self.template.miner)
    }

    /// Template hash of the share.
    pub fn template_hash(&self) -> Result<Hash, PrimitivesError> {
        self.template.hash()
    }

    /// Share commitment `H("swanomaly/v1/share-leaf", borsh(leaf))`.
    pub fn commitment(&self) -> Result<Hash, PrimitivesError> {
        hash_borsh(tags::SHARE_LEAF, self)
    }
}

/// Merkle root of a paid share list: leaves are `borsh(ShareLeaf)` (B.3, ADR 0006).
pub fn share_root(leaves: &[ShareLeaf]) -> Result<Hash, PrimitivesError> {
    let encoded = leaves.iter().map(crate::hash::encode).collect::<Result<Vec<_>, _>>()?;
    Ok(crate::merkle::merkle_root(&encoded))
}

/// Merkle root of a transaction list: leaves are `borsh(SignedTransaction)` (ADR 0006).
pub fn tx_root(transactions: &[SignedTransaction]) -> Result<Hash, PrimitivesError> {
    let encoded = transactions.iter().map(crate::hash::encode).collect::<Result<Vec<_>, _>>()?;
    Ok(crate::merkle::merkle_root(&encoded))
}
