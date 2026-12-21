//! Key-value state committed by the Jellyfish Merkle Tree (§6.2, §6.18, B.6).
//!
//! Values are Borsh bytes stored under typed [`StateKey`]s; the tree holds
//! H("swanomaly/v1/state-key", kind ‖ id) → H("swanomaly/v1/state-value", value). A missing key and a
//! default value are the same thing: writers delete a key instead of storing a default value, so
//! the root is canonical.
//!
//! Execution never writes to the [`Store`] directly. It works on an [`Overlay`], whose journal
//! lets a caller undo a failed transaction, and the resulting [`ChangeSet`] is committed in one
//! step that returns the [`Undo`] record kept for reorganisations (§6.18 "undo data").

use std::collections::BTreeMap;

use borsh::{BorshDeserialize, BorshSerialize};

use swanomaly_primitives::hash::{Hash, ZERO_HASH};
use swanomaly_primitives::state::{StateKind, state_key};
use swanomaly_primitives::{Address, hash::encode};

use crate::error::StateError;
use crate::jmt::{self, MemoryNodeStore, SparseMerkleProof, TreeUpdate, Version};

/// A typed state key: kind byte and id bytes (B.6, ADR 0006 row 7).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, BorshSerialize, BorshDeserialize)]
pub struct StateKey {
    /// Kind.
    pub kind: StateKind,
    /// Id bytes.
    pub id: Vec<u8>,
}

impl StateKey {
    /// Account, id = 21-byte address.
    #[must_use]
    pub fn account(address: &Address) -> StateKey {
        StateKey { kind: StateKind::Account, id: address.0.to_vec() }
    }
    /// Table, id = `table_id` u32 LE.
    #[must_use]
    pub fn table(table_id: u32) -> StateKey {
        StateKey { kind: StateKind::Table, id: table_id.to_le_bytes().to_vec() }
    }
    /// Sponsorship, id = 32-byte sponsorship id.
    #[must_use]
    pub fn sponsorship(id: &Hash) -> StateKey {
        StateKey { kind: StateKind::Sponsorship, id: id.to_vec() }
    }
    /// The difficulty anchor, id = empty.
    #[must_use]
    pub fn difficulty_anchor() -> StateKey {
        StateKey { kind: StateKind::DifficultyAnchor, id: Vec::new() }
    }
    /// Chain totals, id = empty.
    #[must_use]
    pub fn chain_totals() -> StateKey {
        StateKey { kind: StateKind::ChainTotals, id: Vec::new() }
    }
    /// Schedule of an activation height, id = height u64 LE.
    #[must_use]
    pub fn schedule(height: u64) -> StateKey {
        StateKey { kind: StateKind::Schedule, id: height.to_le_bytes().to_vec() }
    }
    /// Rewards of an address waiting for maturity, id = 21-byte address (ADR 0087).
    #[must_use]
    pub fn maturing(address: &Address) -> StateKey {
        StateKey { kind: StateKind::Maturing, id: address.0.to_vec() }
    }
    /// The founder's rolling vesting, id = empty (ADR 0087).
    #[must_use]
    pub fn founder_vesting() -> StateKey {
        StateKey { kind: StateKind::FounderVesting, id: Vec::new() }
    }
    /// A testnet-program participant, id = 21-byte address (ADR 0087).
    #[must_use]
    pub fn testnet_participant(address: &Address) -> StateKey {
        StateKey { kind: StateKind::TestnetParticipant, id: address.0.to_vec() }
    }
    /// Tokenomics genesis parameters, id = empty (ADR 0087).
    #[must_use]
    pub fn tokenomics() -> StateKey {
        StateKey { kind: StateKind::Tokenomics, id: Vec::new() }
    }
    /// The model of a table, id = `table_id` u32 LE (ADR 0142).
    #[must_use]
    pub fn model(table_id: u32) -> StateKey {
        StateKey { kind: StateKind::Model, id: table_id.to_le_bytes().to_vec() }
    }
    /// The held-out window of a table's model, id = `table_id` u32 LE (ADR 0142).
    #[must_use]
    pub fn heldout(table_id: u32) -> StateKey {
        StateKey { kind: StateKind::Heldout, id: table_id.to_le_bytes().to_vec() }
    }
    /// The dataset hash of a table's real-data model, id = `table_id` u32 LE (ADR 0149 part C).
    #[must_use]
    pub fn dataset(table_id: u32) -> StateKey {
        StateKey { kind: StateKind::Dataset, id: table_id.to_le_bytes().to_vec() }
    }
    /// The founder's payout address, id = empty (ADR 0164).
    #[must_use]
    pub fn founder_payout() -> StateKey {
        StateKey { kind: StateKind::FounderPayout, id: Vec::new() }
    }
    /// Training switches, id = empty (ADR 0142).
    #[must_use]
    pub fn training_params() -> StateKey {
        StateKey { kind: StateKind::TrainingParams, id: Vec::new() }
    }
    /// The JMT key.
    #[must_use]
    pub fn hash(&self) -> Hash {
        state_key(self.kind, &self.id)
    }
}

/// Writes produced by executing a block: `Some(bytes)` stores, `None` deletes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeSet {
    /// Writes by key.
    pub writes: BTreeMap<StateKey, Option<Vec<u8>>>,
}

impl ChangeSet {
    fn tree_batch(&self) -> BTreeMap<Hash, Option<Hash>> {
        self.writes.iter().map(|(k, v)| (k.hash(), v.as_deref().map(jmt::value_hash))).collect()
    }
}

/// What a commit replaced, to roll it back during a reorganisation.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Undo {
    /// Tree version before the commit.
    pub previous_version: Option<Version>,
    /// Root before the commit.
    pub previous_root: Hash,
    /// Previous value of every written key.
    pub previous: Vec<(StateKey, Option<Vec<u8>>)>,
}

/// Committed state: values plus the versioned tree.
#[derive(Debug, Clone, Default)]
pub struct Store {
    values: BTreeMap<StateKey, Vec<u8>>,
    nodes: MemoryNodeStore,
    version: Option<Version>,
    root: Hash,
    /// Nodes written by the last commit (the node persists them with the block, ADR 0031).
    last_update: Option<TreeUpdate>,
    /// Set when the tree was rebuilt from the values: persisted nodes no longer match it.
    rebuilt: bool,
}

impl Store {
    /// An empty store (root = 32 zero bytes).
    #[must_use]
    pub fn new() -> Store {
        Store { root: ZERO_HASH, ..Store::default() }
    }

    /// Current state root.
    #[must_use]
    pub fn root(&self) -> Hash {
        self.root
    }

    /// Current tree version.
    #[must_use]
    pub fn version(&self) -> Option<Version> {
        self.version
    }

    /// Raw value bytes.
    #[must_use]
    pub fn get_raw(&self, key: &StateKey) -> Option<&[u8]> {
        self.values.get(key).map(Vec::as_slice)
    }

    /// Decoded value.
    pub fn get<T: BorshDeserialize>(&self, key: &StateKey) -> Result<Option<T>, StateError> {
        self.get_raw(key).map(|b| T::try_from_slice(b).map_err(|_| StateError::Corrupt)).transpose()
    }

    /// Every stored entry of one kind, in key order.
    pub fn iter_kind(&self, kind: StateKind) -> impl Iterator<Item = (&StateKey, &Vec<u8>)> {
        let start = StateKey { kind, id: Vec::new() };
        self.values.range(start..).take_while(move |(k, _)| k.kind == kind)
    }

    /// Number of stored entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the store is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn next_version(&self) -> Version {
        self.version.map_or(0, |v| v + 1)
    }

    /// The root the state would have after `changes`, without committing.
    pub fn preview_root(&self, changes: &ChangeSet) -> Result<Hash, StateError> {
        let up = jmt::apply_batch(&self.nodes, self.version, self.next_version(), &changes.tree_batch())?;
        Ok(up.root)
    }

    /// Commits `changes` as a new tree version.
    pub fn commit(&mut self, changes: ChangeSet) -> Result<Undo, StateError> {
        let up: TreeUpdate = jmt::apply_batch(&self.nodes, self.version, self.next_version(), &changes.tree_batch())?;
        let mut previous = Vec::with_capacity(changes.writes.len());
        for (key, value) in changes.writes {
            let old = match value {
                Some(bytes) => self.values.insert(key.clone(), bytes),
                None => self.values.remove(&key),
            };
            previous.push((key, old));
        }
        let undo = Undo { previous_version: self.version, previous_root: self.root, previous };
        self.nodes.write(&up);
        self.version = Some(up.version);
        self.root = up.root;
        self.last_update = Some(up);
        Ok(undo)
    }

    /// Rolls back the last commit. Undo records must be applied newest first.
    ///
    /// When the tree version named by the record is no longer in memory (the node restarted
    /// and rebuilt its tree), the tree is rebuilt from the restored values. Either way the root
    /// must equal the record's previous root, or the store reports corruption.
    pub fn revert(&mut self, undo: Undo) -> Result<(), StateError> {
        for (key, old) in undo.previous {
            match old {
                Some(bytes) => self.values.insert(key, bytes),
                None => self.values.remove(&key),
            };
        }
        let in_memory = undo.previous_version.is_some_and(|v| {
            self.version.is_some_and(|cur| v <= cur) && self.nodes.root_hash(v) == Some(undo.previous_root)
        });
        if in_memory {
            self.nodes.rollback(undo.previous_version);
            self.version = undo.previous_version;
            self.root = undo.previous_root;
        } else {
            self.rebuild()?;
        }
        if self.root == undo.previous_root { Ok(()) } else { Err(StateError::Corrupt) }
    }

    /// A store holding `values`, with its tree built in one batch (node start-up, snapshots).
    pub fn from_values(values: BTreeMap<StateKey, Vec<u8>>) -> Result<Store, StateError> {
        let mut store = Store { values, ..Store::new() };
        store.rebuild()?;
        Ok(store)
    }

    /// Rebuilds the tree from the current values as a fresh version 0.
    fn rebuild(&mut self) -> Result<(), StateError> {
        self.rebuilt |= self.nodes.is_backed();
        self.nodes = MemoryNodeStore::default();
        self.last_update = None;
        if self.values.is_empty() {
            self.version = None;
            self.root = ZERO_HASH;
            return Ok(());
        }
        let batch = ChangeSet { writes: self.values.iter().map(|(k, v)| (k.clone(), Some(v.clone()))).collect() };
        let up = jmt::apply_batch(&self.nodes, None, 0, &batch.tree_batch())?;
        self.nodes.write(&up);
        self.version = Some(0);
        self.root = up.root;
        self.last_update = Some(up);
        Ok(())
    }

    /// A store over persisted tree nodes (node start-up without rebuilding the tree, ADR 0031):
    /// the root stored for `version` must be `expected_root`.
    pub fn from_persisted(
        values: BTreeMap<StateKey, Vec<u8>>,
        backing: jmt::Backing,
        version: Version,
        expected_root: &Hash,
    ) -> Result<Store, StateError> {
        let nodes = MemoryNodeStore::with_backing(backing);
        if nodes.root_hash(version).as_ref() != Some(expected_root) {
            return Err(StateError::Corrupt);
        }
        Ok(Store { values, nodes, version: Some(version), root: *expected_root, ..Store::new() })
    }

    /// Nodes written by the last commit or rebuild.
    #[must_use]
    pub fn last_update(&self) -> Option<&TreeUpdate> {
        self.last_update.as_ref()
    }

    /// Whether the tree was rebuilt since it was loaded from persisted nodes (they then no
    /// longer match: the node stops persisting and rebuilds them at its next start).
    #[must_use]
    pub fn rebuilt(&self) -> bool {
        self.rebuilt
    }

    /// Whether the tree reads persisted nodes.
    #[must_use]
    pub fn is_backed(&self) -> bool {
        self.nodes.is_backed()
    }

    /// Attaches persisted nodes after they were written (first start of an older database).
    pub fn attach(&mut self, backing: jmt::Backing) {
        self.nodes.set_backing(backing);
    }

    /// Drops from memory the nodes of versions before `version` when they are persisted.
    pub fn evict_before(&mut self, version: Version) {
        self.nodes.evict_before(version);
    }

    /// Every stored entry, in key order (persistence, snapshots).
    pub fn entries(&self) -> impl Iterator<Item = (&StateKey, &Vec<u8>)> {
        self.values.iter()
    }

    /// Drops tree nodes no longer needed by versions at or after `oldest_kept`.
    pub fn prune(&mut self, oldest_kept: Version) {
        self.nodes.prune(oldest_kept);
    }

    /// Value and proof of `key` against the current root (light clients, snapshots).
    pub fn prove(&self, key: &StateKey) -> Result<(Option<Vec<u8>>, SparseMerkleProof), StateError> {
        let Some(version) = self.version else {
            return Ok((None, SparseMerkleProof { leaf: None, siblings: Vec::new() }));
        };
        let (_, proof) = jmt::get_with_proof(&self.nodes, version, &key.hash())?;
        Ok((self.values.get(key).cloned(), proof))
    }

    /// Recomputes the root from every value with the reference definition (snapshot checks of
    /// §6.18).
    #[must_use]
    pub fn reference_root(&self) -> Hash {
        let map: BTreeMap<Hash, Hash> = self.values.iter().map(|(k, v)| (k.hash(), jmt::value_hash(v))).collect();
        jmt::reference_root(&map)
    }
}

/// Uncommitted writes on top of a [`Store`], with a journal for per-transaction rollback.
#[derive(Debug)]
pub struct Overlay<'a> {
    store: &'a Store,
    writes: BTreeMap<StateKey, Option<Vec<u8>>>,
    journal: Vec<(StateKey, Prior)>,
}

/// What a key held in the overlay before a write.
#[derive(Debug)]
enum Prior {
    /// The overlay had no entry for the key.
    Untouched,
    /// The overlay held this pending write.
    Pending(Option<Vec<u8>>),
}

/// Position in the journal, returned by [`Overlay::checkpoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint(usize);

impl<'a> Overlay<'a> {
    /// An empty overlay.
    #[must_use]
    pub fn new(store: &'a Store) -> Overlay<'a> {
        Overlay { store, writes: BTreeMap::new(), journal: Vec::new() }
    }

    /// A read view of an earlier state: the committed store with `writes` applied on top (the previous values of the undo records of
    /// the blocks above a fork point, newest first, give the state of the fork point).
    #[must_use]
    pub fn with_writes(store: &'a Store, writes: BTreeMap<StateKey, Option<Vec<u8>>>) -> Overlay<'a> {
        Overlay { store, writes, journal: Vec::new() }
    }

    /// The committed store underneath.
    #[must_use]
    pub fn store(&self) -> &Store {
        self.store
    }

    /// Raw value bytes, overlay first.
    #[must_use]
    pub fn get_raw(&self, key: &StateKey) -> Option<&[u8]> {
        match self.writes.get(key) {
            Some(Some(bytes)) => Some(bytes.as_slice()),
            Some(None) => None,
            None => self.store.get_raw(key),
        }
    }

    /// Decoded value.
    pub fn get<T: BorshDeserialize>(&self, key: &StateKey) -> Result<Option<T>, StateError> {
        self.get_raw(key).map(|b| T::try_from_slice(b).map_err(|_| StateError::Corrupt)).transpose()
    }

    fn write(&mut self, key: StateKey, value: Option<Vec<u8>>) {
        let previous = self.writes.insert(key.clone(), value).map_or(Prior::Untouched, Prior::Pending);
        self.journal.push((key, previous));
    }

    /// Stores a value.
    pub fn put<T: BorshSerialize>(&mut self, key: StateKey, value: &T) -> Result<(), StateError> {
        let bytes = encode(value)?;
        self.write(key, Some(bytes));
        Ok(())
    }

    /// Deletes a key.
    pub fn delete(&mut self, key: StateKey) {
        self.write(key, None);
    }

    /// Every entry of one kind, committed and pending merged, in key order.
    #[must_use]
    pub fn entries_of_kind(&self, kind: StateKind) -> Vec<(StateKey, Vec<u8>)> {
        let mut merged: BTreeMap<StateKey, Vec<u8>> =
            self.store.iter_kind(kind).map(|(k, v)| (k.clone(), v.clone())).collect();
        for (k, v) in self.writes.iter().filter(|(k, _)| k.kind == kind) {
            match v {
                Some(bytes) => merged.insert(k.clone(), bytes.clone()),
                None => merged.remove(k),
            };
        }
        merged.into_iter().collect()
    }

    /// Current journal position.
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint(self.journal.len())
    }

    /// Undoes every write after `checkpoint`.
    pub fn rollback(&mut self, checkpoint: Checkpoint) {
        while self.journal.len() > checkpoint.0 {
            if let Some((key, previous)) = self.journal.pop() {
                match previous {
                    Prior::Pending(v) => self.writes.insert(key, v),
                    Prior::Untouched => self.writes.remove(&key),
                };
            }
        }
    }

    /// The pending writes as a change set.
    #[must_use]
    pub fn into_changes(self) -> ChangeSet {
        ChangeSet { writes: self.writes }
    }

    /// The pending writes, cloned.
    #[must_use]
    pub fn changes(&self) -> ChangeSet {
        ChangeSet { writes: self.writes.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_primitives::state::Account;

    fn addr(i: u8) -> Address {
        Address::from_ed25519_public_key(&[i; 32])
    }

    #[test]
    fn commit_revert_and_proofs() {
        let mut store = Store::new();
        assert_eq!(store.root(), ZERO_HASH);
        let mut o = Overlay::new(&store);
        for i in 0..20u8 {
            o.put(StateKey::account(&addr(i)), &Account { balance: u64::from(i) + 1, ..Account::default() }).unwrap();
        }
        let changes = o.into_changes();
        let preview = store.preview_root(&changes).unwrap();
        let undo = store.commit(changes).unwrap();
        assert_eq!(store.root(), preview);
        assert_eq!(store.root(), store.reference_root());
        let r1 = store.root();

        let (value, proof) = store.prove(&StateKey::account(&addr(3))).unwrap();
        let value = value.unwrap();
        assert!(proof.verify(&r1, &StateKey::account(&addr(3)).hash(), Some(&jmt::value_hash(&value))));
        let (absent, proof) = store.prove(&StateKey::account(&addr(99))).unwrap();
        assert!(absent.is_none());
        assert!(proof.verify(&r1, &StateKey::account(&addr(99)).hash(), None));

        let mut o = Overlay::new(&store);
        o.delete(StateKey::account(&addr(0)));
        let undo2 = store.commit(o.into_changes()).unwrap();
        assert_ne!(store.root(), r1);
        assert_eq!(store.root(), store.reference_root());
        store.revert(undo2).unwrap();
        assert_eq!(store.root(), r1);
        assert_eq!(store.get::<Account>(&StateKey::account(&addr(0))).unwrap().unwrap().balance, 1);
        store.revert(undo).unwrap();
        assert_eq!(store.root(), ZERO_HASH);
        assert!(store.is_empty());
    }

    #[test]
    fn overlay_journal_rolls_back_one_transaction() {
        let store = Store::new();
        let mut o = Overlay::new(&store);
        o.put(StateKey::chain_totals(), &7u64).unwrap();
        let cp = o.checkpoint();
        o.put(StateKey::chain_totals(), &8u64).unwrap();
        o.put(StateKey::difficulty_anchor(), &1u8).unwrap();
        o.rollback(cp);
        assert_eq!(o.get::<u64>(&StateKey::chain_totals()).unwrap(), Some(7));
        assert!(o.get_raw(&StateKey::difficulty_anchor()).is_none());
        assert_eq!(o.into_changes().writes.len(), 1);
    }

    #[test]
    fn kinds_are_listed_in_key_order() {
        let mut store = Store::new();
        let mut o = Overlay::new(&store);
        for id in [1003u32, 1001, 2001] {
            o.put(StateKey::table(id), &id).unwrap();
        }
        store.commit(o.into_changes()).unwrap();
        let mut o = Overlay::new(&store);
        o.delete(StateKey::table(1001));
        o.put(StateKey::table(1002), &1002u32).unwrap();
        let ids: Vec<u32> =
            o.entries_of_kind(StateKind::Table).iter().map(|(_, v)| u32::try_from_slice(v).unwrap()).collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.contains(&1002) && !ids.contains(&1001));
    }

    /// After a restart the tree is rebuilt from the values; undo records written before the
    /// restart still roll the state back exactly.
    #[test]
    fn revert_after_restart_rebuilds_the_tree() {
        let mut store = Store::new();
        let mut undos = Vec::new();
        let mut roots = vec![store.root()];
        for round in 0..4u8 {
            let mut o = Overlay::new(&store);
            for i in 0..5u8 {
                o.put(
                    StateKey::account(&addr(i)),
                    &Account { balance: u64::from(round * 10 + i) + 1, ..Account::default() },
                )
                .unwrap();
            }
            o.delete(StateKey::account(&addr(round)));
            undos.push(store.commit(o.into_changes()).unwrap());
            roots.push(store.root());
        }
        let values: BTreeMap<StateKey, Vec<u8>> = store.entries().map(|(k, v)| (k.clone(), v.clone())).collect();
        let mut restarted = Store::from_values(values).unwrap();
        assert_eq!(restarted.root(), store.root());
        while let Some(undo) = undos.pop() {
            roots.pop();
            restarted.revert(undo).unwrap();
            assert_eq!(restarted.root(), *roots.last().unwrap());
        }
        assert!(restarted.is_empty());

        // A record that does not match the current state is reported, not applied silently.
        let mut s = Store::new();
        let mut o = Overlay::new(&s);
        o.put(StateKey::difficulty_anchor(), &1u8).unwrap();
        let mut bad = s.commit(o.into_changes()).unwrap();
        bad.previous_root = [7; 32];
        assert_eq!(s.revert(bad), Err(StateError::Corrupt));
    }
}
