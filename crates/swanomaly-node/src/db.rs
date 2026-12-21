//! On-disk chain database (§6.18, ADR 0014).
//!
//! `RocksDB` column families:
//!
//! | Family | Key | Value |
//! | --- | --- | --- |
//! | `headers` | block hash | `borsh(BlockHeader)` |
//! | `bodies` | block hash | `borsh(BlockBody)` |
//! | `state` | `borsh(StateKey)` | state value bytes (registry entries are state kind `Table`) |
//! | `undo` | block hash | `borsh(Undo)` of a connected block |
//! | `indexes` | `h` ‖ height (u64 BE) | hash of the best-chain block at that height |
//! | `meta` | name | genesis hash, tip hash, pruned height, fast-sync snapshot height, tree version |
//! | `jmt` | version (u64 BE) ‖ `borsh(NibblePath)` | `borsh(Node)` of the Jellyfish Merkle Tree |
//! | `jmt_stale` | replacing version (u64 BE) ‖ sequence (u32 BE) | `jmt` key of a replaced node |
//!
//! Connecting or disconnecting a block is one atomic write batch, so a crash never leaves the
//! state, the tree, the undo data and the tip out of step. At start-up the tree is read from
//! the `jmt` family (ADR 0031); a database without it (older, or after a deep reorganisation
//! rebuilt the tree) gets its tree rebuilt from `state` once and written.

use std::collections::BTreeMap;
use std::path::Path;

use borsh::BorshDeserialize;
use std::sync::Arc;

use rocksdb::{ColumnFamilyDescriptor, DB, IteratorMode, Options, WriteBatch};

use swanomaly_primitives::block::{Block, BlockBody, BlockHeader};
use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_state::jmt::{Backing, Node, NodeKey, NodeReader, TreeUpdate, Version};
use swanomaly_state::{ChangeSet, StateKey, Undo};

const HEADERS: &str = "headers";
const BODIES: &str = "bodies";
const STATE: &str = "state";
const UNDO: &str = "undo";
const INDEXES: &str = "indexes";
const META: &str = "meta";
const JMT: &str = "jmt";
const JMT_STALE: &str = "jmt_stale";
const FAMILIES: [&str; 8] = [HEADERS, BODIES, STATE, UNDO, INDEXES, META, JMT, JMT_STALE];
const META_TREE_VERSION: &[u8] = b"tree-version";

const META_GENESIS: &[u8] = b"genesis";
const META_TIP: &[u8] = b"tip";
const META_PRUNED: &[u8] = b"pruned";
const META_SNAPSHOT_BASE: &[u8] = b"snapshot-base";

/// Database failures.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// `RocksDB` failed.
    #[error("rocksdb: {0}")]
    Rocks(#[from] rocksdb::Error),
    /// A stored value does not decode.
    #[error("corrupt record in `{0}`")]
    Corrupt(&'static str),
    /// Encoding failed.
    #[error("encoding failed")]
    Encoding,
}

fn height_key(height: u64) -> [u8; 9] {
    let mut k = [0u8; 9];
    k[0] = b'h';
    k[1..].copy_from_slice(&height.to_be_bytes());
    k
}

fn enc<T: borsh::BorshSerialize>(v: &T) -> Result<Vec<u8>, DbError> {
    encode(v).map_err(|_| DbError::Encoding)
}

fn dec<T: BorshDeserialize>(bytes: &[u8], family: &'static str) -> Result<T, DbError> {
    T::try_from_slice(bytes).map_err(|_| DbError::Corrupt(family))
}

/// The chain database.
pub struct ChainDb {
    db: Arc<DB>,
}

fn jmt_key(key: &NodeKey) -> Result<Vec<u8>, DbError> {
    let mut out = key.version.to_be_bytes().to_vec();
    out.extend(enc(&key.path)?);
    Ok(out)
}

/// Reads tree nodes from the `jmt` family (behind the in-memory tree of the state store).
struct TreeReader {
    db: Arc<DB>,
}

impl NodeReader for TreeReader {
    fn node(&self, key: &NodeKey) -> Option<Node> {
        let cf = self.db.cf_handle(JMT)?;
        let bytes = self.db.get_cf(cf, jmt_key(key).ok()?).ok()??;
        Node::try_from_slice(&bytes).ok()
    }
}

impl ChainDb {
    /// Opens or creates the database in `path`.
    pub fn open(path: &Path) -> Result<ChainDb, DbError> {
        let mut opts = Options::default();
        opts.create_if_missing(true);
        opts.create_missing_column_families(true);
        let cfs = FAMILIES.iter().map(|n| ColumnFamilyDescriptor::new(*n, Options::default()));
        Ok(ChainDb { db: Arc::new(DB::open_cf_descriptors(&opts, path, cfs)?) })
    }

    fn cf(&self, name: &'static str) -> Result<&rocksdb::ColumnFamily, DbError> {
        self.db.cf_handle(name).ok_or(DbError::Corrupt(name))
    }

    fn get(&self, family: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, DbError> {
        Ok(self.db.get_cf(self.cf(family)?, key)?)
    }

    /// Genesis hash, once initialised.
    pub fn genesis(&self) -> Result<Option<Hash>, DbError> {
        self.get(META, META_GENESIS)?.map(|b| dec(&b, META)).transpose()
    }

    /// Tip hash.
    pub fn tip(&self) -> Result<Option<Hash>, DbError> {
        self.get(META, META_TIP)?.map(|b| dec(&b, META)).transpose()
    }

    /// A header.
    pub fn header(&self, hash: &Hash) -> Result<Option<BlockHeader>, DbError> {
        self.get(HEADERS, hash)?.map(|b| dec(&b, HEADERS)).transpose()
    }

    /// A full block.
    pub fn block(&self, hash: &Hash) -> Result<Option<Block>, DbError> {
        let Some(header) = self.header(hash)? else { return Ok(None) };
        let Some(body) = self.get(BODIES, hash)?.map(|b| dec::<BlockBody>(&b, BODIES)).transpose()? else {
            return Ok(None);
        };
        Ok(Some(Block { header, body }))
    }

    /// Hash of the best-chain block at a height.
    pub fn hash_at(&self, height: u64) -> Result<Option<Hash>, DbError> {
        self.get(INDEXES, &height_key(height))?.map(|b| dec(&b, INDEXES)).transpose()
    }

    /// Undo record of a connected block.
    pub fn undo(&self, hash: &Hash) -> Result<Option<Undo>, DbError> {
        self.get(UNDO, hash)?.map(|b| dec(&b, UNDO)).transpose()
    }

    /// Every stored header (start-up index).
    pub fn headers(&self) -> Result<Vec<(Hash, BlockHeader)>, DbError> {
        let mut out = Vec::new();
        for item in self.db.iterator_cf(self.cf(HEADERS)?, IteratorMode::Start) {
            let (k, v) = item?;
            out.push((dec(&k, HEADERS)?, dec(&v, HEADERS)?));
        }
        Ok(out)
    }

    /// Every state entry (start-up rebuild of the tree).
    pub fn state(&self) -> Result<BTreeMap<StateKey, Vec<u8>>, DbError> {
        let mut out = BTreeMap::new();
        for item in self.db.iterator_cf(self.cf(STATE)?, IteratorMode::Start) {
            let (k, v) = item?;
            out.insert(dec(&k, STATE)?, v.to_vec());
        }
        Ok(out)
    }

    /// Stores a block without connecting it (side chains, orphans resolved later).
    pub fn put_block(&self, hash: &Hash, block: &Block) -> Result<(), DbError> {
        let mut batch = WriteBatch::default();
        batch.put_cf(self.cf(HEADERS)?, hash, enc(&block.header)?);
        batch.put_cf(self.cf(BODIES)?, hash, enc(&block.body)?);
        self.db.write(batch)?;
        Ok(())
    }

    /// Removes the header and body of a block that is not on the best chain.
    pub fn delete_block(&self, hash: &Hash) -> Result<(), DbError> {
        let mut batch = WriteBatch::default();
        batch.delete_cf(self.cf(HEADERS)?, hash);
        batch.delete_cf(self.cf(BODIES)?, hash);
        self.db.write(batch)?;
        Ok(())
    }

    fn write_state(&self, batch: &mut WriteBatch, writes: &BTreeMap<StateKey, Option<Vec<u8>>>) -> Result<(), DbError> {
        let cf = self.cf(STATE)?;
        for (key, value) in writes {
            let k = enc(key)?;
            match value {
                Some(v) => batch.put_cf(cf, k, v),
                None => batch.delete_cf(cf, k),
            }
        }
        Ok(())
    }

    /// Writes the genesis block and state.
    pub fn init_genesis(&self, hash: &Hash, block: &Block, changes: &ChangeSet) -> Result<(), DbError> {
        let mut batch = WriteBatch::default();
        batch.put_cf(self.cf(HEADERS)?, hash, enc(&block.header)?);
        batch.put_cf(self.cf(BODIES)?, hash, enc(&block.body)?);
        self.write_state(&mut batch, &changes.writes)?;
        batch.put_cf(self.cf(INDEXES)?, height_key(0), enc(hash)?);
        batch.put_cf(self.cf(META)?, META_GENESIS, enc(hash)?);
        batch.put_cf(self.cf(META)?, META_TIP, enc(hash)?);
        self.db.write(batch)?;
        Ok(())
    }

    /// Connects a validated block on top of the tip, atomically.
    pub fn connect(&self, hash: &Hash, block: &Block, changes: &ChangeSet, undo: &Undo) -> Result<(), DbError> {
        self.connect_with_tree(hash, block, changes, undo, None)
    }

    fn connect_batch(
        &self,
        batch: &mut WriteBatch,
        hash: &Hash,
        block: &Block,
        changes: &ChangeSet,
        undo: &Undo,
    ) -> Result<(), DbError> {
        batch.put_cf(self.cf(HEADERS)?, hash, enc(&block.header)?);
        batch.put_cf(self.cf(BODIES)?, hash, enc(&block.body)?);
        self.write_state(batch, &changes.writes)?;
        batch.put_cf(self.cf(UNDO)?, hash, enc(undo)?);
        batch.put_cf(self.cf(INDEXES)?, height_key(block.header.height), enc(hash)?);
        batch.put_cf(self.cf(META)?, META_TIP, enc(hash)?);
        Ok(())
    }

    /// Connects a block and persists its tree nodes in the same batch (when the database keeps
    /// a tree).
    pub fn connect_with_tree(
        &self,
        hash: &Hash,
        block: &Block,
        changes: &ChangeSet,
        undo: &Undo,
        tree: Option<&TreeUpdate>,
    ) -> Result<(), DbError> {
        let persisted = self.get(META, META_TREE_VERSION)?.is_some();
        let mut batch = WriteBatch::default();
        self.connect_batch(&mut batch, hash, block, changes, undo)?;
        if let (true, Some(update)) = (persisted, tree) {
            self.put_tree(&mut batch, update)?;
        }
        self.db.write(batch)?;
        Ok(())
    }

    /// The persisted tree and its version, when the database has one.
    pub fn tree(&self) -> Result<Option<(Backing, Version)>, DbError> {
        let Some(version) = self.get(META, META_TREE_VERSION)?.map(|b| dec::<Version>(&b, META)).transpose()? else {
            return Ok(None);
        };
        let reader: Backing = Arc::new(TreeReader { db: Arc::clone(&self.db) });
        Ok(Some((reader, version)))
    }

    fn put_tree(&self, batch: &mut WriteBatch, update: &TreeUpdate) -> Result<(), DbError> {
        let jmt = self.cf(JMT)?;
        for (key, node) in &update.new_nodes {
            batch.put_cf(jmt, jmt_key(key)?, enc(node)?);
        }
        let stale = self.cf(JMT_STALE)?;
        for (seq, key) in update.stale.iter().enumerate() {
            let mut k = update.version.to_be_bytes().to_vec();
            k.extend_from_slice(&u32::try_from(seq).map_err(|_| DbError::Encoding)?.to_be_bytes());
            batch.put_cf(stale, k, jmt_key(key)?);
        }
        batch.put_cf(self.cf(META)?, META_TREE_VERSION, enc(&update.version)?);
        Ok(())
    }

    fn clear_tree(&self, batch: &mut WriteBatch) -> Result<(), DbError> {
        for family in [JMT, JMT_STALE] {
            let cf = self.cf(family)?;
            for item in self.db.iterator_cf(cf, IteratorMode::Start) {
                batch.delete_cf(cf, item?.0);
            }
        }
        batch.delete_cf(self.cf(META)?, META_TREE_VERSION);
        Ok(())
    }

    /// Replaces the persisted tree by a freshly built one (first start of an older database).
    pub fn write_tree(&self, update: &TreeUpdate) -> Result<(), DbError> {
        let mut batch = WriteBatch::default();
        self.clear_tree(&mut batch)?;
        self.put_tree(&mut batch, update)?;
        self.db.write(batch)?;
        Ok(())
    }

    /// Forgets the persisted tree (it no longer matches the in-memory one).
    pub fn invalidate_tree(&self) -> Result<(), DbError> {
        let mut batch = WriteBatch::default();
        self.clear_tree(&mut batch)?;
        self.db.write(batch)?;
        Ok(())
    }

    /// Deletes the nodes made stale by versions up to `oldest_kept` (pruned tree history).
    pub fn prune_tree(&self, oldest_kept: Version) -> Result<(), DbError> {
        let mut batch = WriteBatch::default();
        let (jmt, stale) = (self.cf(JMT)?, self.cf(JMT_STALE)?);
        let end = oldest_kept.saturating_add(1).to_be_bytes();
        for item in self.db.iterator_cf(stale, IteratorMode::Start) {
            let (k, v) = item?;
            if k.get(..8).is_none_or(|p| p >= &end[..]) {
                break;
            }
            batch.delete_cf(jmt, &v);
            batch.delete_cf(stale, &k);
        }
        self.db.write(batch)?;
        Ok(())
    }

    /// Drops bodies and undo records of best-chain blocks below `height`; headers, the height
    /// index and state stay. Resumes from the last pruned height.
    pub fn prune_below(&self, height: u64) -> Result<(), DbError> {
        let from: u64 = self.get(META, META_PRUNED)?.map(|b| dec(&b, META)).transpose()?.unwrap_or(1);
        if height <= from {
            return Ok(());
        }
        let mut batch = WriteBatch::default();
        for h in from..height {
            if let Some(hash) = self.hash_at(h)? {
                batch.delete_cf(self.cf(BODIES)?, hash);
                batch.delete_cf(self.cf(UNDO)?, hash);
            }
        }
        batch.put_cf(self.cf(META)?, META_PRUNED, enc(&height)?);
        self.db.write(batch)?;
        Ok(())
    }

    /// Installs a verified snapshot (fast sync, §6.18): the headers from height 1 to the
    /// snapshot block, its state in place of the current one, and the tip at that block. Bodies
    /// and undo records below the snapshot do not exist, as in pruned mode, so the node neither
    /// serves those bodies nor reorganises below the snapshot.
    pub fn install_snapshot(
        &self,
        headers: &[(Hash, BlockHeader)],
        state: &BTreeMap<StateKey, Vec<u8>>,
    ) -> Result<(), DbError> {
        let Some((tip, last)) = headers.last() else { return Ok(()) };
        let mut batch = WriteBatch::default();
        for (hash, header) in headers {
            batch.put_cf(self.cf(HEADERS)?, hash, enc(header)?);
            batch.put_cf(self.cf(INDEXES)?, height_key(header.height), enc(hash)?);
        }
        let cf = self.cf(STATE)?;
        for item in self.db.iterator_cf(cf, IteratorMode::Start) {
            batch.delete_cf(cf, item?.0);
        }
        for (key, value) in state {
            batch.put_cf(cf, enc(key)?, value);
        }
        // The tree is rebuilt from the installed state at the next start.
        self.clear_tree(&mut batch)?;
        batch.put_cf(self.cf(META)?, META_TIP, enc(tip)?);
        batch.put_cf(self.cf(META)?, META_PRUNED, enc(&last.height.saturating_add(1))?);
        batch.put_cf(self.cf(META)?, META_SNAPSHOT_BASE, enc(&last.height)?);
        self.db.write(batch)?;
        Ok(())
    }

    /// Height of the snapshot this database was fast-synced from, if any.
    pub fn snapshot_base(&self) -> Result<Option<u64>, DbError> {
        self.get(META, META_SNAPSHOT_BASE)?.map(|b| dec(&b, META)).transpose()
    }

    /// Disconnects the tip block, restoring the state its undo record describes.
    pub fn disconnect(&self, hash: &Hash, height: u64, undo: &Undo, new_tip: &Hash) -> Result<(), DbError> {
        let mut batch = WriteBatch::default();
        // The tree version this block wrote goes with it.
        if self.get(META, META_TREE_VERSION)?.is_some() {
            let dropped: Version = undo.previous_version.map_or(0, |v| v + 1);
            let (from, to) = (dropped.to_be_bytes(), dropped.saturating_add(1).to_be_bytes());
            batch.delete_range_cf(self.cf(JMT)?, from, to);
            batch.delete_range_cf(self.cf(JMT_STALE)?, from, to);
            match undo.previous_version {
                Some(v) => batch.put_cf(self.cf(META)?, META_TREE_VERSION, enc(&v)?),
                None => batch.delete_cf(self.cf(META)?, META_TREE_VERSION),
            }
        }
        let restore: BTreeMap<StateKey, Option<Vec<u8>>> = undo.previous.iter().cloned().collect();
        self.write_state(&mut batch, &restore)?;
        batch.delete_cf(self.cf(UNDO)?, hash);
        batch.delete_cf(self.cf(INDEXES)?, height_key(height));
        batch.put_cf(self.cf(META)?, META_TIP, enc(new_tip)?);
        self.db.write(batch)?;
        Ok(())
    }
}

/// Storage used by [`crate::chain::Chain`]: [`ChainDb`] in the node, memory in simulations
/// (`tests/netsim`).
pub trait ChainStore {
    /// Genesis hash, once initialised.
    fn genesis(&self) -> Result<Option<Hash>, DbError>;
    /// Tip hash.
    fn tip(&self) -> Result<Option<Hash>, DbError>;
    /// Every stored header (start-up index).
    fn headers(&self) -> Result<Vec<(Hash, BlockHeader)>, DbError>;
    /// Every state entry (start-up rebuild of the tree).
    fn state(&self) -> Result<BTreeMap<StateKey, Vec<u8>>, DbError>;
    /// A full block.
    fn block(&self, hash: &Hash) -> Result<Option<Block>, DbError>;
    /// Undo record of a connected block.
    fn undo(&self, hash: &Hash) -> Result<Option<Undo>, DbError>;
    /// Writes the genesis block and state.
    fn init_genesis(&mut self, hash: &Hash, block: &Block, changes: &ChangeSet) -> Result<(), DbError>;
    /// Stores a block without connecting it.
    fn put_block(&mut self, hash: &Hash, block: &Block) -> Result<(), DbError>;
    /// Removes a stored block that is not on the best chain (a side block evicted to bound the storage). Stores that keep nothing
    /// beyond the best chain may ignore it.
    fn delete_block(&mut self, _hash: &Hash) -> Result<(), DbError> {
        Ok(())
    }
    /// Connects a validated block on top of the tip, atomically.
    fn connect(&mut self, hash: &Hash, block: &Block, changes: &ChangeSet, undo: &Undo) -> Result<(), DbError>;
    /// Disconnects the tip block.
    fn disconnect(&mut self, hash: &Hash, height: u64, undo: &Undo, new_tip: &Hash) -> Result<(), DbError>;
    /// Drops bodies and undo data of best-chain blocks below `height` (pruned mode, §6.18).
    fn prune_below(&mut self, height: u64) -> Result<(), DbError>;
    /// The persisted state tree and its version (none in memory-only stores).
    fn tree(&self) -> Result<Option<(Backing, Version)>, DbError> {
        Ok(None)
    }
    /// Replaces the persisted tree by a freshly built one.
    fn write_tree(&mut self, _update: &TreeUpdate) -> Result<(), DbError> {
        Ok(())
    }
    /// Forgets the persisted tree.
    fn invalidate_tree(&mut self) -> Result<(), DbError> {
        Ok(())
    }
    /// Deletes tree nodes made stale up to `oldest_kept`.
    fn prune_tree(&mut self, _oldest_kept: Version) -> Result<(), DbError> {
        Ok(())
    }
    /// Connects a block, persisting its tree nodes in the same atomic write when supported.
    fn connect_with_tree(
        &mut self,
        hash: &Hash,
        block: &Block,
        changes: &ChangeSet,
        undo: &Undo,
        _tree: Option<&TreeUpdate>,
    ) -> Result<(), DbError> {
        self.connect(hash, block, changes, undo)
    }
}

impl ChainStore for ChainDb {
    fn genesis(&self) -> Result<Option<Hash>, DbError> {
        ChainDb::genesis(self)
    }
    fn tip(&self) -> Result<Option<Hash>, DbError> {
        ChainDb::tip(self)
    }
    fn headers(&self) -> Result<Vec<(Hash, BlockHeader)>, DbError> {
        ChainDb::headers(self)
    }
    fn state(&self) -> Result<BTreeMap<StateKey, Vec<u8>>, DbError> {
        ChainDb::state(self)
    }
    fn block(&self, hash: &Hash) -> Result<Option<Block>, DbError> {
        ChainDb::block(self, hash)
    }
    fn undo(&self, hash: &Hash) -> Result<Option<Undo>, DbError> {
        ChainDb::undo(self, hash)
    }
    fn init_genesis(&mut self, hash: &Hash, block: &Block, changes: &ChangeSet) -> Result<(), DbError> {
        ChainDb::init_genesis(self, hash, block, changes)
    }
    fn put_block(&mut self, hash: &Hash, block: &Block) -> Result<(), DbError> {
        ChainDb::put_block(self, hash, block)
    }
    fn delete_block(&mut self, hash: &Hash) -> Result<(), DbError> {
        ChainDb::delete_block(self, hash)
    }
    fn connect(&mut self, hash: &Hash, block: &Block, changes: &ChangeSet, undo: &Undo) -> Result<(), DbError> {
        ChainDb::connect(self, hash, block, changes, undo)
    }
    fn disconnect(&mut self, hash: &Hash, height: u64, undo: &Undo, new_tip: &Hash) -> Result<(), DbError> {
        ChainDb::disconnect(self, hash, height, undo, new_tip)
    }
    fn prune_below(&mut self, height: u64) -> Result<(), DbError> {
        ChainDb::prune_below(self, height)
    }
    fn tree(&self) -> Result<Option<(Backing, Version)>, DbError> {
        ChainDb::tree(self)
    }
    fn write_tree(&mut self, update: &TreeUpdate) -> Result<(), DbError> {
        ChainDb::write_tree(self, update)
    }
    fn invalidate_tree(&mut self) -> Result<(), DbError> {
        ChainDb::invalidate_tree(self)
    }
    fn prune_tree(&mut self, oldest_kept: Version) -> Result<(), DbError> {
        ChainDb::prune_tree(self, oldest_kept)
    }
    fn connect_with_tree(
        &mut self,
        hash: &Hash,
        block: &Block,
        changes: &ChangeSet,
        undo: &Undo,
        tree: Option<&TreeUpdate>,
    ) -> Result<(), DbError> {
        ChainDb::connect_with_tree(self, hash, block, changes, undo, tree)
    }
}
