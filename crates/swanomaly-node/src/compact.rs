//! Compact block relay (§6.17, ADR 0018): blocks are gossiped as their header, short ids of
//! their transactions (first 8 bytes of each transaction id) and the rest of the body. A
//! receiver rebuilds the block from its mempool and checks `tx_root`; when a transaction is
//! missing it fetches the full block from the sender.
//!
//! Gossip payloads start with a kind byte: 0 = full `borsh(Block)`, 1 = `borsh(CompactBlock)`.

use borsh::{BorshDeserialize, BorshSerialize};

use swanomaly_primitives::block::{Block, BlockBody, BlockHeader, ShareLeaf, tx_root};
use swanomaly_primitives::hash::encode;
use swanomaly_primitives::params::MAX_BLOCK_SIZE;
use swanomaly_primitives::transaction::SignedTransaction;

/// Gossip kind byte of a full block.
pub const FULL: u8 = 0;
/// Gossip kind byte of a compact block.
pub const COMPACT: u8 = 1;

/// The most transactions a compact block may name: a transaction is far larger than 64 bytes, so a block of `MAX_BLOCK_SIZE` bytes holds fewer.
/// Gossip lets a message carry about 275,000 short ids; a longer list than a block can hold is refused (review 2026-12-19, H2).
pub const MAX_COMPACT_TXS: usize = MAX_BLOCK_SIZE / 64;

/// A block without its transactions, which are named by short ids.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct CompactBlock {
    /// Header.
    pub header: BlockHeader,
    /// First 8 bytes of each transaction id, in block order.
    pub short_ids: Vec<[u8; 8]>,
    /// Paid shares.
    pub share_payouts: Vec<ShareLeaf>,
}

/// Short id of a transaction: the first 8 bytes of its id.
#[must_use]
pub fn short_id(tx: &SignedTransaction) -> [u8; 8] {
    let id = tx.tx.id().unwrap_or_default();
    let mut s = [0u8; 8];
    s.copy_from_slice(&id[..8]);
    s
}

impl CompactBlock {
    /// The compact form of a block.
    #[must_use]
    pub fn of(block: &Block) -> CompactBlock {
        CompactBlock {
            header: block.header.clone(),
            short_ids: block.body.transactions.iter().map(short_id).collect(),
            share_payouts: block.body.share_payouts.clone(),
        }
    }

    /// Rebuilds the block from transactions found by `lookup`; `None` when one is missing or the
    /// rebuilt transactions do not match `tx_root` (a short-id collision).
    pub fn rebuild(&self, lookup: impl Fn(&[u8; 8]) -> Option<SignedTransaction>) -> Option<Block> {
        // Refused before any lookup: a repeated id (a block never holds a transaction twice) or a list longer than a block can hold.
        if self.short_ids.len() > MAX_COMPACT_TXS {
            return None;
        }
        let mut seen = std::collections::BTreeSet::new();
        if !self.short_ids.iter().all(|id| seen.insert(*id)) {
            return None;
        }
        let transactions = self.short_ids.iter().map(lookup).collect::<Option<Vec<_>>>()?;
        if tx_root(&transactions).ok()? != self.header.tx_root {
            return None;
        }
        Some(Block {
            header: self.header.clone(),
            body: BlockBody { transactions, share_payouts: self.share_payouts.clone() },
        })
    }
}

/// A decoded block gossip message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gossip {
    /// A full block.
    Full(Block),
    /// A compact block.
    Compact(CompactBlock),
}

/// The gossip payload of a block (compact form).
#[must_use]
pub fn encode_gossip(block: &Block) -> Vec<u8> {
    let mut out = vec![COMPACT];
    out.extend(encode(&CompactBlock::of(block)).unwrap_or_default());
    out
}

/// Decodes a block gossip payload.
#[must_use]
pub fn decode_gossip(data: &[u8]) -> Option<Gossip> {
    match data.split_first()? {
        (&FULL, rest) => Block::try_from_slice(rest).ok().map(Gossip::Full),
        (&COMPACT, rest) => CompactBlock::try_from_slice(rest).ok().map(Gossip::Compact),
        _ => None,
    }
}
