//! # swanomaly-indexer
//!
//! The indexer of §18.1 (ADR 0040): it follows a node, keeps the best chain's public data in a
//! store, and rolls back on reorganisations of any depth the node accepts (§18.7). Only the public
//! data of §7.2 enters the store: block headers, transactions, paid share leaves. Nothing private
//! exists on the chain, and the indexer adds nothing.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use swanomaly_primitives::block::Block;
use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::transaction::TxKind;
use swanomaly_primitives::{Address, Network};

/// Indexer errors.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    /// The store refused or failed.
    #[error("store: {0}")]
    Store(String),
    /// The node failed or answered something inconsistent.
    #[error("node: {0}")]
    Node(String),
    /// A block does not extend the stored tip.
    #[error("block {0} does not extend the stored tip")]
    NotNext(u64),
}

/// The public fields of a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockRow {
    /// Height.
    pub height: u64,
    /// Block hash (hex).
    pub hash: String,
    /// Parent hash (hex).
    pub prev_hash: String,
    /// Timestamp (unix seconds).
    pub timestamp: u64,
    /// Drawn table.
    pub table_id: u32,
    /// Table version.
    pub table_version: u32,
    /// Difficulty, bit units.
    pub difficulty_bits: i64,
    /// Rarity, bit units.
    pub rarity_bits: i64,
    /// Winner's payout address.
    pub miner: String,
    /// Trace digest D of the winning attempt (hex): every node replays the attempt and gets it again.
    pub trace_digest: String,
    /// Nonce of the winning attempt (hex), public in the block header (ADR 0139).
    pub nonce: String,
    /// Transactions in the block.
    pub tx_count: u32,
    /// Paid shares of the previous round.
    pub share_count: u32,
}

/// The public fields of a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxRow {
    /// Transaction id (hex).
    pub id: String,
    /// Height of the including block.
    pub height: u64,
    /// Position in the block.
    pub position: u32,
    /// Sender.
    pub sender: String,
    /// Sender nonce.
    pub nonce: u64,
    /// Fee, cygnets.
    pub fee: u64,
    /// Kind name (`transfer`, `sponsor_table`, …).
    pub kind: String,
    /// Recipient, when the kind has one.
    pub recipient: Option<String>,
    /// Amount, cygnets, when the kind has one.
    pub amount: Option<u64>,
    /// Sponsored table, for `sponsor_table`.
    pub table_id: Option<u32>,
    /// Memo (hex), for `transfer`.
    pub memo: Option<String>,
    /// Duration in blocks, for `sponsor_table`: the share pools a campaign feeds follow from it.
    pub duration_blocks: Option<u32>,
}

/// A paid share leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareRow {
    /// Height of the paying block.
    pub height: u64,
    /// Position in the paid list.
    pub position: u32,
    /// Payout address.
    pub miner: String,
    /// Leaf commitment (hex).
    pub commitment: String,
}

/// A block won by an address, with the fees its transactions paid (rewards are derived from the
/// emission schedule, §6.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinedBlock {
    /// Block row.
    pub block: BlockRow,
    /// Sum of the block's transaction fees, cygnets.
    pub fees: u64,
}

/// The shares of one address paid in one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharePayout {
    /// Height of the paying block.
    pub height: u64,
    /// Its timestamp.
    pub timestamp: u64,
    /// Leaves of this address in the paid list.
    pub mine: u32,
    /// Every leaf of the paid list.
    pub paid: u32,
}

/// Everything the indexer keeps for one block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indexed {
    /// Block row.
    pub block: BlockRow,
    /// Its transactions.
    pub txs: Vec<TxRow>,
    /// Its paid shares.
    pub shares: Vec<ShareRow>,
}

fn kind_name(k: &TxKind) -> &'static str {
    match k {
        TxKind::Transfer { .. } => "transfer",
        TxKind::MultisigCreate { .. } => "multisig_create",
        TxKind::MultisigUpdate { .. } => "multisig_update",
        TxKind::SponsorTable { .. } => "sponsor_table",
        TxKind::RegistryUpdate { .. } => "registry_update",
        TxKind::MultisigRotate { .. } => "multisig_rotate",
    }
}

fn addr(a: &Address, network: Network) -> String {
    a.encode(network).unwrap_or_else(|_| hex::encode(a.0))
}

/// Extracts the public rows of a block.
pub fn extract(hash: &Hash, block: &Block, network: Network) -> Result<Indexed, IndexError> {
    let h = &block.header;
    let mut txs = Vec::with_capacity(block.body.transactions.len());
    for (i, stx) in block.body.transactions.iter().enumerate() {
        let t = &stx.tx;
        let id = t.id().map_err(|e| IndexError::Node(e.to_string()))?;
        let (recipient, amount, table_id, memo) = match &t.kind {
            TxKind::Transfer { to, amount, memo } => {
                (Some(addr(to, network)), Some(*amount), None, Some(hex::encode(memo)))
            }
            TxKind::SponsorTable { table_id, amount, .. } => (None, Some(*amount), Some(*table_id), None),
            _ => (None, None, None, None),
        };
        let duration_blocks = match &t.kind {
            TxKind::SponsorTable { duration_blocks, .. } => Some(*duration_blocks),
            _ => None,
        };
        txs.push(TxRow {
            id: hex::encode(id),
            height: h.height,
            position: u32::try_from(i).unwrap_or(u32::MAX),
            sender: addr(&t.sender, network),
            nonce: t.nonce,
            fee: t.fee,
            kind: kind_name(&t.kind).into(),
            recipient,
            amount,
            table_id,
            memo,
            duration_blocks,
        });
    }
    let shares = block
        .body
        .share_payouts
        .iter()
        .enumerate()
        .map(|(i, leaf)| {
            Ok(ShareRow {
                height: h.height,
                position: u32::try_from(i).unwrap_or(u32::MAX),
                miner: addr(&leaf.miner(), network),
                commitment: hex::encode(leaf.commitment().map_err(|e| IndexError::Node(e.to_string()))?),
            })
        })
        .collect::<Result<Vec<_>, IndexError>>()?;
    Ok(Indexed {
        block: BlockRow {
            height: h.height,
            hash: hex::encode(hash),
            prev_hash: hex::encode(h.prev_hash),
            timestamp: h.timestamp,
            table_id: h.table_id,
            table_version: h.table_version,
            difficulty_bits: h.difficulty_bits,
            rarity_bits: h.rarity_bits,
            miner: addr(&h.miner, network),
            trace_digest: hex::encode(h.trace_digest),
            nonce: hex::encode(h.nonce),
            tx_count: u32::try_from(txs.len()).unwrap_or(u32::MAX),
            share_count: u32::try_from(shares.len()).unwrap_or(u32::MAX),
        },
        txs,
        shares,
    })
}

/// The indexer's storage of the best chain.
pub trait Store: Send + Sync {
    /// The stored tip (height, hash).
    fn tip(&self) -> Result<Option<(u64, String)>, IndexError>;
    /// The stored hash at a height.
    fn hash_at(&self, height: u64) -> Result<Option<String>, IndexError>;
    /// Appends the next block (its parent must be the stored tip; height 0 on an empty store).
    fn append(&self, block: &Indexed) -> Result<(), IndexError>;
    /// Drops every block above `height` (and their rows).
    fn rollback_to(&self, height: u64) -> Result<(), IndexError>;
    /// A block by height.
    fn block(&self, height: u64) -> Result<Option<Indexed>, IndexError>;
    /// A transaction by id.
    fn tx(&self, id: &str) -> Result<Option<TxRow>, IndexError>;
    /// Transactions sent or received by an address, newest first, at most `limit`.
    fn address_txs(&self, address: &str, limit: u32) -> Result<Vec<TxRow>, IndexError>;
    /// Block rows below `before` (or from the tip), newest first, at most `limit`.
    fn blocks(&self, before: Option<u64>, limit: u32) -> Result<Vec<BlockRow>, IndexError>;
    /// The height of a block hash on the best chain.
    fn height_of(&self, hash: &str) -> Result<Option<u64>, IndexError>;
    /// Blocks won by `miner` below `before` (or from the tip), newest first, at most `limit`.
    fn mined_blocks(&self, miner: &str, before: Option<u64>, limit: u32) -> Result<Vec<MinedBlock>, IndexError>;
    /// Blocks that paid shares of `miner` below `before`, newest first, at most `limit`.
    fn share_payouts(&self, miner: &str, before: Option<u64>, limit: u32) -> Result<Vec<SharePayout>, IndexError>;
    /// How many distinct addresses the best chain has shown: miners (the genesis block excluded), paid share holders, senders and recipients.
    /// A wallet is made on its owner's device and nobody counts it before it acts: this is the number of wallets that have been seen on chain.
    fn address_count(&self) -> Result<u64, IndexError>;
}

fn check_next(tip: Option<&(u64, String)>, b: &BlockRow) -> Result<(), IndexError> {
    let ok = match tip {
        None => b.height == 0,
        Some((h, hash)) => b.height == h + 1 && b.prev_hash == *hash,
    };
    if ok { Ok(()) } else { Err(IndexError::NotNext(b.height)) }
}

/// In-memory store (tests, short devnets).
#[derive(Default)]
pub struct MemoryStore(Mutex<BTreeMap<u64, Indexed>>);

impl MemoryStore {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, BTreeMap<u64, Indexed>>, IndexError> {
        self.0.lock().map_err(|_| IndexError::Store("lock".into()))
    }
}

impl Store for MemoryStore {
    fn tip(&self) -> Result<Option<(u64, String)>, IndexError> {
        Ok(self.lock()?.values().next_back().map(|b| (b.block.height, b.block.hash.clone())))
    }
    fn hash_at(&self, height: u64) -> Result<Option<String>, IndexError> {
        Ok(self.lock()?.get(&height).map(|b| b.block.hash.clone()))
    }
    fn append(&self, block: &Indexed) -> Result<(), IndexError> {
        let mut m = self.lock()?;
        let tip = m.values().next_back().map(|b| (b.block.height, b.block.hash.clone()));
        check_next(tip.as_ref(), &block.block)?;
        m.insert(block.block.height, block.clone());
        Ok(())
    }
    fn rollback_to(&self, height: u64) -> Result<(), IndexError> {
        self.lock()?.retain(|h, _| *h <= height);
        Ok(())
    }
    fn block(&self, height: u64) -> Result<Option<Indexed>, IndexError> {
        Ok(self.lock()?.get(&height).cloned())
    }
    fn tx(&self, id: &str) -> Result<Option<TxRow>, IndexError> {
        Ok(self.lock()?.values().flat_map(|b| &b.txs).find(|t| t.id == id).cloned())
    }
    fn address_txs(&self, address: &str, limit: u32) -> Result<Vec<TxRow>, IndexError> {
        let m = self.lock()?;
        Ok(m.values()
            .rev()
            .flat_map(|b| b.txs.iter().rev())
            .filter(|t| t.sender == address || t.recipient.as_deref() == Some(address))
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .cloned()
            .collect())
    }
    fn blocks(&self, before: Option<u64>, limit: u32) -> Result<Vec<BlockRow>, IndexError> {
        let m = self.lock()?;
        Ok(m.values()
            .rev()
            .filter(|b| before.is_none_or(|x| b.block.height < x))
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .map(|b| b.block.clone())
            .collect())
    }
    fn height_of(&self, hash: &str) -> Result<Option<u64>, IndexError> {
        Ok(self.lock()?.values().find(|b| b.block.hash == hash).map(|b| b.block.height))
    }
    fn mined_blocks(&self, miner: &str, before: Option<u64>, limit: u32) -> Result<Vec<MinedBlock>, IndexError> {
        let m = self.lock()?;
        Ok(m.values()
            .rev()
            .filter(|b| b.block.miner == miner && before.is_none_or(|x| b.block.height < x))
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .map(|b| MinedBlock { block: b.block.clone(), fees: b.txs.iter().map(|t| t.fee).sum() })
            .collect())
    }
    fn share_payouts(&self, miner: &str, before: Option<u64>, limit: u32) -> Result<Vec<SharePayout>, IndexError> {
        let m = self.lock()?;
        Ok(m.values()
            .rev()
            .filter(|b| before.is_none_or(|x| b.block.height < x))
            .filter_map(|b| {
                let mine = b.shares.iter().filter(|s| s.miner == miner).count();
                (mine > 0).then(|| SharePayout {
                    height: b.block.height,
                    timestamp: b.block.timestamp,
                    mine: u32::try_from(mine).unwrap_or(u32::MAX),
                    paid: u32::try_from(b.shares.len()).unwrap_or(u32::MAX),
                })
            })
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .collect())
    }
    fn address_count(&self) -> Result<u64, IndexError> {
        let m = self.lock()?;
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for b in m.values() {
            if b.block.height > 0 {
                seen.insert(&b.block.miner);
            }
            seen.extend(b.shares.iter().map(|s| s.miner.as_str()));
            for t in &b.txs {
                seen.insert(&t.sender);
                seen.extend(t.recipient.as_deref());
            }
        }
        Ok(u64::try_from(seen.len()).unwrap_or(u64::MAX))
    }
}

/// Where blocks come from (the node in production, a fake chain in tests). Blocking.
pub trait ChainSource {
    /// The source's tip height.
    fn tip(&self) -> Result<u64, IndexError>;
    /// The best-chain block hash (hex) at a height.
    fn hash_at(&self, height: u64) -> Result<String, IndexError>;
    /// The best-chain block at a height, extracted.
    fn block(&self, height: u64) -> Result<Indexed, IndexError>;
}

/// What one sync round did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncReport {
    /// Blocks rolled back.
    pub rolled_back: u64,
    /// Blocks appended.
    pub appended: u64,
}

/// Brings the store to the source's tip: finds the last common block, rolls back above it, and
/// appends the source's blocks. Blocking: run it outside an async runtime.
pub fn sync(source: &dyn ChainSource, store: &dyn Store) -> Result<SyncReport, IndexError> {
    let mut report = SyncReport::default();
    let target = source.tip()?;
    let Some((mut h, _)) = store.tip()? else {
        for height in 0..=target {
            store.append(&source.block(height)?)?;
            report.appended += 1;
        }
        return Ok(report);
    };
    // Walk down from the lower tip until both chains agree.
    h = h.min(target);
    loop {
        let ours = store.hash_at(h)?;
        if ours.is_some() && ours == Some(source.hash_at(h)?) {
            break;
        }
        if h == 0 {
            return Err(IndexError::Node("the node follows another genesis".into()));
        }
        h -= 1;
    }
    let (stored_tip, _) = store.tip()?.unwrap_or((0, String::new()));
    if stored_tip > h {
        report.rolled_back = stored_tip - h;
        store.rollback_to(h)?;
    }
    for height in h + 1..=target {
        store.append(&source.block(height)?)?;
        report.appended += 1;
    }
    Ok(report)
}

pub mod node;
pub mod pg;

#[cfg(test)]
mod tests;
