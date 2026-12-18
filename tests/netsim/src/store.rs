//! In-memory chain storage for simulated nodes, in pruned mode (§6.18).
//!
//! The simulated node never restarts, so state values are kept only for genesis (the node's
//! own `Store` holds the live state) and blocks and undo records are dropped once they are
//! more than `keep` blocks below the tip. Reorganisations stay within that window (720 < keep).

use std::collections::BTreeMap;

use swanomaly_node::db::{ChainStore, DbError};
use swanomaly_primitives::block::{Block, BlockHeader};
use swanomaly_primitives::hash::Hash;
use swanomaly_state::{ChangeSet, StateKey, Undo};

/// Pruned in-memory storage.
#[derive(Debug, Default)]
pub struct MemStore {
    genesis: Option<Hash>,
    tip: Option<Hash>,
    blocks: BTreeMap<Hash, Block>,
    undo: BTreeMap<Hash, Undo>,
    by_height: BTreeMap<u64, Vec<Hash>>,
    genesis_state: BTreeMap<StateKey, Vec<u8>>,
}

impl MemStore {
    /// Drops blocks and undo records below `height`.
    pub fn prune_below(&mut self, height: u64) {
        let keep = self.by_height.split_off(&height);
        for hashes in self.by_height.values() {
            for h in hashes {
                if Some(*h) != self.genesis {
                    self.blocks.remove(h);
                    self.undo.remove(h);
                }
            }
        }
        self.by_height = keep;
    }

    fn insert(&mut self, hash: &Hash, block: &Block) {
        if self.blocks.insert(*hash, block.clone()).is_none() {
            self.by_height.entry(block.header.height).or_default().push(*hash);
        }
    }
}

impl ChainStore for MemStore {
    fn genesis(&self) -> Result<Option<Hash>, DbError> {
        Ok(self.genesis)
    }
    fn tip(&self) -> Result<Option<Hash>, DbError> {
        Ok(self.tip)
    }
    fn headers(&self) -> Result<Vec<(Hash, BlockHeader)>, DbError> {
        Ok(self.blocks.iter().map(|(h, b)| (*h, b.header.clone())).collect())
    }
    fn state(&self) -> Result<BTreeMap<StateKey, Vec<u8>>, DbError> {
        Ok(self.genesis_state.clone())
    }
    fn block(&self, hash: &Hash) -> Result<Option<Block>, DbError> {
        Ok(self.blocks.get(hash).cloned())
    }
    fn undo(&self, hash: &Hash) -> Result<Option<Undo>, DbError> {
        Ok(self.undo.get(hash).cloned())
    }
    fn init_genesis(&mut self, hash: &Hash, block: &Block, changes: &ChangeSet) -> Result<(), DbError> {
        self.genesis = Some(*hash);
        self.tip = Some(*hash);
        self.insert(hash, block);
        self.genesis_state =
            changes.writes.iter().filter_map(|(k, v)| v.as_ref().map(|v| (k.clone(), v.clone()))).collect();
        Ok(())
    }
    fn put_block(&mut self, hash: &Hash, block: &Block) -> Result<(), DbError> {
        self.insert(hash, block);
        Ok(())
    }
    fn connect(&mut self, hash: &Hash, block: &Block, _changes: &ChangeSet, undo: &Undo) -> Result<(), DbError> {
        self.insert(hash, block);
        self.undo.insert(*hash, undo.clone());
        self.tip = Some(*hash);
        Ok(())
    }
    fn disconnect(&mut self, hash: &Hash, _height: u64, _undo: &Undo, new_tip: &Hash) -> Result<(), DbError> {
        self.undo.remove(hash);
        self.tip = Some(*new_tip);
        Ok(())
    }
    fn prune_below(&mut self, height: u64) -> Result<(), DbError> {
        MemStore::prune_below(self, height);
        Ok(())
    }
}
