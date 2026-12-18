//! Jellyfish Merkle Tree (§6.2, §6.18, B.6, ADR 0013).
//!
//! Storage is a versioned 16-ary tree, as in Diem's Jellyfish Merkle Tree: internal nodes have up
//! to 16 children indexed by one nibble of the key, leaves hold a key and the hash of its value,
//! and every update writes new nodes under a new version while the replaced nodes are marked
//! stale (kept until pruned, so older roots stay readable and reorganisations can roll back).
//!
//! The commitment is the root of the equivalent binary sparse Merkle tree of depth 256 in which
//! every subtree holding exactly one leaf is replaced by that leaf, built with the Merkle rules
//! of B.1 (ADR 0013):
//!
//! - leaf = H("swanomaly/v1/merkle", 0x00 ‖ key ‖ `value_hash`), `value_hash` =
//!   H("swanomaly/v1/state-value", value bytes)
//! - node = H("swanomaly/v1/merkle", 0x01 ‖ left ‖ right)
//! - an empty subtree is 32 zero bytes
//!
//! Key bits are read most significant bit first from byte 0; bit 0 selects the left child. The
//! root depends only on the set of (key, value) pairs, never on insertion order or batching.
//! [`reference_root`] computes it directly and is the definition the executable spec mirrors.

use std::collections::BTreeMap;

use borsh::{BorshDeserialize, BorshSerialize};

use swanomaly_primitives::hash::{Hash, ZERO_HASH, tagged_hash};
use swanomaly_primitives::merkle::node_hash;
use swanomaly_primitives::tags;

use crate::error::StateError;

/// Tree version. Strictly increasing; independent of block height.
pub type Version = u64;

/// Number of children of an internal node.
const RADIX: usize = 16;

/// `value_hash` = H("swanomaly/v1/state-value", value bytes).
#[must_use]
pub fn value_hash(value: &[u8]) -> Hash {
    tagged_hash(tags::STATE_VALUE, value)
}

/// Leaf hash = H("swanomaly/v1/merkle", 0x00 ‖ key ‖ `value_hash`).
#[must_use]
pub fn leaf_hash(key: &Hash, value_hash: &Hash) -> Hash {
    let mut bytes = [0u8; 64];
    bytes[..32].copy_from_slice(key);
    bytes[32..].copy_from_slice(value_hash);
    swanomaly_primitives::merkle::leaf_hash(&bytes)
}

/// Bit `i` of a key, most significant bit of byte 0 first.
#[must_use]
pub fn bit(key: &Hash, i: usize) -> bool {
    (key[i / 8] >> (7 - (i % 8))) & 1 == 1
}

/// Nibble `i` of a key (0..64), high nibble of byte 0 first.
#[must_use]
pub fn nibble(key: &Hash, i: usize) -> usize {
    let byte = key[i / 2];
    usize::from(if i.is_multiple_of(2) { byte >> 4 } else { byte & 0x0F })
}

fn common_prefix_bits(a: &Hash, b: &Hash) -> usize {
    for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
        let diff = x ^ y;
        if diff != 0 {
            return i * 8 + diff.leading_zeros() as usize;
        }
    }
    256
}

/// Path of nibbles from the root to a node.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, BorshSerialize, BorshDeserialize)]
pub struct NibblePath(Vec<u8>);

impl NibblePath {
    /// Number of nibbles.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this is the root path.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// This path extended by one nibble.
    #[must_use]
    pub fn child(&self, nibble: usize) -> NibblePath {
        let mut v = self.0.clone();
        // nibble < 16 by construction.
        v.push(u8::try_from(nibble).unwrap_or(0));
        NibblePath(v)
    }
}

/// Storage key of a node: the version that wrote it and its position.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, BorshSerialize, BorshDeserialize)]
pub struct NodeKey {
    /// Version that wrote the node.
    pub version: Version,
    /// Position in the tree.
    pub path: NibblePath,
}

impl NodeKey {
    fn root(version: Version) -> NodeKey {
        NodeKey { version, path: NibblePath::default() }
    }
}

/// Reference from an internal node to one child.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Child {
    /// Version of the child node.
    pub version: Version,
    /// Hash of the child subtree.
    pub hash: Hash,
    /// Whether the child is a leaf.
    pub is_leaf: bool,
}

/// An internal node with up to 16 children.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct InternalNode {
    /// Children indexed by nibble.
    pub children: [Option<Child>; RADIX],
}

impl InternalNode {
    /// Hash of the node: the binary tree over its children with the single-leaf rule.
    #[must_use]
    pub fn hash(&self) -> Hash {
        range_hash(&self.children, 0, RADIX)
    }
}

/// A leaf: a key and the hash of its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct LeafNode {
    /// JMT key, H("swanomaly/v1/state-key", kind ‖ id).
    pub key: Hash,
    /// H("swanomaly/v1/state-value", value).
    pub value_hash: Hash,
}

impl LeafNode {
    /// Leaf hash.
    #[must_use]
    pub fn hash(&self) -> Hash {
        leaf_hash(&self.key, &self.value_hash)
    }
}

/// A stored node.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Node {
    /// Root of an empty tree.
    Null,
    /// Internal node.
    Internal(Box<InternalNode>),
    /// Leaf.
    Leaf(LeafNode),
}

impl Node {
    /// Hash of the subtree rooted here.
    #[must_use]
    pub fn hash(&self) -> Hash {
        match self {
            Node::Null => ZERO_HASH,
            Node::Internal(n) => n.hash(),
            Node::Leaf(l) => l.hash(),
        }
    }
}

/// Binary hash of children[lo..lo + width]: empty is zero, a lone leaf is lifted unchanged, a lone
/// internal child keeps its depth.
fn range_hash(children: &[Option<Child>; RADIX], lo: usize, width: usize) -> Hash {
    let mut present = children[lo..lo + width].iter().flatten();
    match (present.next(), present.next()) {
        (None, _) => ZERO_HASH,
        (Some(c), None) if c.is_leaf || width == 1 => c.hash,
        _ => {
            let half = width / 2;
            node_hash(&range_hash(children, lo, half), &range_hash(children, lo + half, half))
        }
    }
}

/// Read access to stored nodes.
pub trait NodeReader {
    /// The node stored under `key`, if any.
    fn node(&self, key: &NodeKey) -> Option<Node>;
}

/// Nodes written and nodes made stale by one version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TreeUpdate {
    /// Version written.
    pub version: Version,
    /// Root hash at that version.
    pub root: Hash,
    /// New nodes.
    pub new_nodes: Vec<(NodeKey, Node)>,
    /// Nodes of earlier versions replaced by this version.
    pub stale: Vec<NodeKey>,
}

enum Sub {
    Empty,
    Leaf(LeafNode),
    Internal(Hash),
}

enum Slot {
    Keep(Child),
    Leaf(LeafNode),
    Internal(Hash),
}

struct Updater<'a, R: NodeReader> {
    reader: &'a R,
    version: Version,
    new_nodes: Vec<(NodeKey, Node)>,
    stale: Vec<NodeKey>,
}

impl<R: NodeReader> Updater<'_, R> {
    fn load(&self, key: &NodeKey) -> Result<Node, StateError> {
        self.reader.node(key).ok_or(StateError::MissingNode)
    }

    /// Updates the subtree at `path`, whose current node is `existing`.
    fn update(
        &mut self,
        existing: Option<(NodeKey, Node)>,
        path: &NibblePath,
        batch: &[(Hash, Option<Hash>)],
    ) -> Result<Sub, StateError> {
        match existing {
            None => self.build(path, batch.iter().filter_map(|(k, v)| v.map(|v| LeafNode { key: *k, value_hash: v }))),
            Some((key, Node::Null)) => {
                self.stale.push(key);
                self.build(path, batch.iter().filter_map(|(k, v)| v.map(|v| LeafNode { key: *k, value_hash: v })))
            }
            Some((key, Node::Leaf(old))) => {
                self.stale.push(key);
                let mut merged: Vec<LeafNode> =
                    batch.iter().filter_map(|(k, v)| v.map(|v| LeafNode { key: *k, value_hash: v })).collect();
                if batch.binary_search_by(|(k, _)| k.cmp(&old.key)).is_err() {
                    let pos = merged.partition_point(|l| l.key < old.key);
                    merged.insert(pos, old);
                }
                self.build(path, merged.into_iter())
            }
            Some((key, Node::Internal(node))) => {
                self.stale.push(key);
                let depth = path.len();
                let mut slots: [Option<Slot>; RADIX] = core::array::from_fn(|i| node.children[i].map(Slot::Keep));
                let mut rest = batch;
                while let Some((first, _)) = rest.first() {
                    let n = nibble(first, depth);
                    let split = rest.partition_point(|(k, _)| nibble(k, depth) == n);
                    let (group, tail) = rest.split_at(split);
                    rest = tail;
                    let child_path = path.child(n);
                    let child_node = match node.children[n] {
                        Some(c) => {
                            let k = NodeKey { version: c.version, path: child_path.clone() };
                            let loaded = self.load(&k)?;
                            Some((k, loaded))
                        }
                        None => None,
                    };
                    slots[n] = match self.update(child_node, &child_path, group)? {
                        Sub::Empty => None,
                        Sub::Leaf(l) => Some(Slot::Leaf(l)),
                        Sub::Internal(h) => Some(Slot::Internal(h)),
                    };
                }
                self.finish(path, slots)
            }
        }
    }

    /// Builds a fresh subtree from sorted leaves.
    fn build(&mut self, path: &NibblePath, leaves: impl Iterator<Item = LeafNode>) -> Result<Sub, StateError> {
        let leaves: Vec<LeafNode> = leaves.collect();
        match leaves.as_slice() {
            [] => Ok(Sub::Empty),
            [only] => Ok(Sub::Leaf(*only)),
            _ => {
                let depth = path.len();
                let mut slots: [Option<Slot>; RADIX] = core::array::from_fn(|_| None);
                let mut rest = leaves.as_slice();
                while let Some(first) = rest.first() {
                    let n = nibble(&first.key, depth);
                    let split = rest.partition_point(|l| nibble(&l.key, depth) == n);
                    let (group, tail) = rest.split_at(split);
                    rest = tail;
                    slots[n] = match self.build(&path.child(n), group.iter().copied())? {
                        Sub::Empty => None,
                        Sub::Leaf(l) => Some(Slot::Leaf(l)),
                        Sub::Internal(h) => Some(Slot::Internal(h)),
                    };
                }
                self.finish(path, slots)
            }
        }
    }

    /// Turns the children of the node at `path` into a node, collapsing a lone leaf upwards.
    fn finish(&mut self, path: &NibblePath, slots: [Option<Slot>; RADIX]) -> Result<Sub, StateError> {
        let count = slots.iter().flatten().count();
        if count == 0 {
            return Ok(Sub::Empty);
        }
        if count == 1 {
            for (n, slot) in slots.iter().enumerate() {
                match slot {
                    Some(Slot::Leaf(l)) => return Ok(Sub::Leaf(*l)),
                    Some(Slot::Keep(c)) if c.is_leaf => {
                        // The lone leaf moves up: it is rewritten at its new position.
                        let key = NodeKey { version: c.version, path: path.child(n) };
                        return match self.load(&key)? {
                            Node::Leaf(l) => {
                                self.stale.push(key);
                                Ok(Sub::Leaf(l))
                            }
                            _ => Err(StateError::MissingNode),
                        };
                    }
                    _ => {}
                }
            }
        }
        let mut children: [Option<Child>; RADIX] = [None; RADIX];
        for (n, slot) in slots.into_iter().enumerate() {
            children[n] = match slot {
                None => None,
                Some(Slot::Keep(c)) => Some(c),
                Some(Slot::Internal(h)) => Some(Child { version: self.version, hash: h, is_leaf: false }),
                Some(Slot::Leaf(l)) => {
                    self.new_nodes.push((NodeKey { version: self.version, path: path.child(n) }, Node::Leaf(l)));
                    Some(Child { version: self.version, hash: l.hash(), is_leaf: true })
                }
            };
        }
        let node = InternalNode { children };
        let hash = node.hash();
        self.new_nodes.push((NodeKey { version: self.version, path: path.clone() }, Node::Internal(Box::new(node))));
        Ok(Sub::Internal(hash))
    }
}

/// Applies a batch of puts (`Some(value_hash)`) and deletes (`None`) on top of version `base`
/// (`None` for the empty tree) and returns the nodes of `version`.
pub fn apply_batch<R: NodeReader>(
    reader: &R,
    base: Option<Version>,
    version: Version,
    batch: &BTreeMap<Hash, Option<Hash>>,
) -> Result<TreeUpdate, StateError> {
    if base.is_some_and(|b| version <= b) {
        return Err(StateError::VersionNotIncreasing);
    }
    let batch: Vec<(Hash, Option<Hash>)> = batch.iter().map(|(k, v)| (*k, *v)).collect();
    let mut up = Updater { reader, version, new_nodes: Vec::new(), stale: Vec::new() };
    let existing = match base {
        Some(b) => {
            let key = NodeKey::root(b);
            let node = reader.node(&key).ok_or(StateError::UnknownVersion)?;
            Some((key, node))
        }
        None => None,
    };
    let root_path = NibblePath::default();
    let root = match up.update(existing, &root_path, &batch)? {
        Sub::Empty => {
            up.new_nodes.push((NodeKey::root(version), Node::Null));
            ZERO_HASH
        }
        Sub::Leaf(l) => {
            up.new_nodes.push((NodeKey::root(version), Node::Leaf(l)));
            l.hash()
        }
        Sub::Internal(h) => h,
    };
    Ok(TreeUpdate { version, root, new_nodes: up.new_nodes, stale: up.stale })
}

/// Proof that a key holds a value hash, or holds nothing, under a root.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct SparseMerkleProof {
    /// The leaf found where the key's path ends, if any (the key's own leaf, or another leaf
    /// occupying the subtree, which proves absence).
    pub leaf: Option<LeafNode>,
    /// Sibling hashes from the root downwards.
    pub siblings: Vec<Hash>,
}

impl SparseMerkleProof {
    /// Verifies inclusion (`value_hash` = `Some`) or absence (`None`) of `key` under `root`.
    #[must_use]
    pub fn verify(&self, root: &Hash, key: &Hash, value_hash: Option<&Hash>) -> bool {
        if self.siblings.len() > 256 {
            return false;
        }
        let start = match (&self.leaf, value_hash) {
            (Some(l), Some(v)) => {
                if l.key != *key || l.value_hash != *v {
                    return false;
                }
                l.hash()
            }
            (Some(l), None) => {
                if l.key == *key || common_prefix_bits(&l.key, key) < self.siblings.len() {
                    return false;
                }
                l.hash()
            }
            (None, Some(_)) => return false,
            (None, None) => ZERO_HASH,
        };
        let acc =
            self.siblings.iter().enumerate().rev().fold(start, |acc, (depth, sib)| {
                if bit(key, depth) { node_hash(sib, &acc) } else { node_hash(&acc, sib) }
            });
        acc == *root
    }
}

/// Reads `key` at `version` with a proof.
pub fn get_with_proof<R: NodeReader>(
    reader: &R,
    version: Version,
    key: &Hash,
) -> Result<(Option<Hash>, SparseMerkleProof), StateError> {
    let mut node_key = NodeKey::root(version);
    let mut node = reader.node(&node_key).ok_or(StateError::UnknownVersion)?;
    let mut siblings = Vec::new();
    loop {
        match node {
            Node::Null => return Ok((None, SparseMerkleProof { leaf: None, siblings })),
            Node::Leaf(l) => {
                let value = (l.key == *key).then_some(l.value_hash);
                return Ok((value, SparseMerkleProof { leaf: Some(l), siblings }));
            }
            Node::Internal(inner) => {
                let n = nibble(key, node_key.path.len());
                let (mut lo, mut width) = (0usize, RADIX);
                while width > 1 {
                    let half = width / 2;
                    let (mine, other) = if n < lo + half { (lo, lo + half) } else { (lo + half, lo) };
                    siblings.push(range_hash(&inner.children, other, half));
                    lo = mine;
                    width = half;
                    let mut present =
                        inner.children[lo..lo + width].iter().enumerate().filter_map(|(i, c)| c.map(|c| (lo + i, c)));
                    match (present.next(), present.next()) {
                        (None, _) => return Ok((None, SparseMerkleProof { leaf: None, siblings })),
                        (Some((idx, c)), None) if c.is_leaf => {
                            let leaf_key = NodeKey { version: c.version, path: node_key.path.child(idx) };
                            return match reader.node(&leaf_key) {
                                Some(Node::Leaf(l)) => {
                                    let value = (l.key == *key).then_some(l.value_hash);
                                    Ok((value, SparseMerkleProof { leaf: Some(l), siblings }))
                                }
                                _ => Err(StateError::MissingNode),
                            };
                        }
                        _ => {}
                    }
                }
                let child = inner.children[n].ok_or(StateError::MissingNode)?;
                node_key = NodeKey { version: child.version, path: node_key.path.child(n) };
                node = reader.node(&node_key).ok_or(StateError::MissingNode)?;
            }
        }
    }
}

/// Root of a key → value-hash map computed directly from the definition (ADR 0013). Used to
/// cross-check the tree and as the model for the executable spec.
#[must_use]
pub fn reference_root(entries: &BTreeMap<Hash, Hash>) -> Hash {
    fn rec(leaves: &[(Hash, Hash)], depth: usize) -> Hash {
        match leaves {
            [] => ZERO_HASH,
            [(k, v)] => leaf_hash(k, v),
            _ => {
                let split = leaves.partition_point(|(k, _)| !bit(k, depth));
                let (left, right) = leaves.split_at(split);
                node_hash(&rec(left, depth + 1), &rec(right, depth + 1))
            }
        }
    }
    let leaves: Vec<(Hash, Hash)> = entries.iter().map(|(k, v)| (*k, *v)).collect();
    rec(&leaves, 0)
}

/// Persistent nodes behind the in-memory store (the node's `RocksDB` tree, ADR 0031).
pub type Backing = std::sync::Arc<dyn NodeReader + Send + Sync>;

/// In-memory node store with stale tracking, pruning and rollback, optionally in front of a
/// persistent store: nodes not in memory are read from it, and nodes already persisted can be
/// evicted from memory.
#[derive(Clone, Default)]
pub struct MemoryNodeStore {
    nodes: BTreeMap<NodeKey, Node>,
    /// Stale nodes, by the version that replaced them.
    stale: BTreeMap<Version, Vec<NodeKey>>,
    backing: Option<Backing>,
}

impl std::fmt::Debug for MemoryNodeStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryNodeStore")
            .field("nodes", &self.nodes.len())
            .field("backed", &self.backing.is_some())
            .finish_non_exhaustive()
    }
}

impl NodeReader for MemoryNodeStore {
    fn node(&self, key: &NodeKey) -> Option<Node> {
        self.nodes.get(key).cloned().or_else(|| self.backing.as_ref().and_then(|b| b.node(key)))
    }
}

impl MemoryNodeStore {
    /// A store in front of persistent nodes.
    #[must_use]
    pub fn with_backing(backing: Backing) -> MemoryNodeStore {
        MemoryNodeStore { backing: Some(backing), ..MemoryNodeStore::default() }
    }

    /// Whether a persistent store is behind this one.
    #[must_use]
    pub fn is_backed(&self) -> bool {
        self.backing.is_some()
    }

    /// Puts a persistent store behind the nodes already in memory.
    pub fn set_backing(&mut self, backing: Backing) {
        self.backing = Some(backing);
    }

    /// Drops the persistent store (the tree was rebuilt and no longer matches it).
    pub fn detach(&mut self) {
        self.backing = None;
    }

    /// With a persistent store, drops from memory the nodes written before `version` (they are
    /// read back from the persistent store when needed).
    pub fn evict_before(&mut self, version: Version) {
        if self.backing.is_some() {
            self.nodes.retain(|k, _| k.version >= version);
        }
    }

    /// Writes the nodes of one update.
    pub fn write(&mut self, update: &TreeUpdate) {
        for (k, n) in &update.new_nodes {
            self.nodes.insert(k.clone(), n.clone());
        }
        if !update.stale.is_empty() {
            self.stale.entry(update.version).or_default().extend(update.stale.iter().cloned());
        }
    }

    /// Removes every node not needed by versions at or after `oldest_kept`.
    pub fn prune(&mut self, oldest_kept: Version) {
        let keep = self.stale.split_off(&(oldest_kept + 1));
        for keys in self.stale.values() {
            for k in keys {
                self.nodes.remove(k);
            }
        }
        self.stale = keep;
    }

    /// Forgets every version after `version` (reorganisation). Fails nothing: nodes of `version`
    /// are still present unless pruned.
    pub fn rollback(&mut self, version: Option<Version>) {
        let first_dropped = version.map_or(0, |v| v + 1);
        self.nodes.retain(|k, _| k.version < first_dropped);
        drop(self.stale.split_off(&first_dropped));
    }

    /// Root hash of a stored version, if its root node is present.
    #[must_use]
    pub fn root_hash(&self, version: Version) -> Option<Hash> {
        self.node(&NodeKey::root(version)).map(|n| n.hash())
    }

    /// Number of stored nodes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the store is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn k(i: u32) -> Hash {
        tagged_hash("test/key", &i.to_le_bytes())
    }
    fn v(i: u32) -> Hash {
        value_hash(&i.to_le_bytes())
    }

    struct Tree {
        store: MemoryNodeStore,
        version: Option<Version>,
        model: BTreeMap<Hash, Hash>,
    }

    impl Tree {
        fn new() -> Tree {
            Tree { store: MemoryNodeStore::default(), version: None, model: BTreeMap::new() }
        }
        fn apply(&mut self, batch: &BTreeMap<Hash, Option<Hash>>) -> Hash {
            let next = self.version.map_or(0, |v| v + 1);
            let up = apply_batch(&self.store, self.version, next, batch).unwrap();
            self.store.write(&up);
            self.version = Some(next);
            for (key, val) in batch {
                match val {
                    Some(h) => self.model.insert(*key, *h),
                    None => self.model.remove(key),
                };
            }
            up.root
        }
    }

    #[test]
    fn empty_and_single_leaf_roots() {
        assert_eq!(reference_root(&BTreeMap::new()), ZERO_HASH);
        let mut t = Tree::new();
        assert_eq!(t.apply(&BTreeMap::new()), ZERO_HASH);
        let root = t.apply(&BTreeMap::from([(k(1), Some(v(1)))]));
        assert_eq!(root, leaf_hash(&k(1), &v(1)), "a lone leaf is the root");
        let root = t.apply(&BTreeMap::from([(k(1), None)]));
        assert_eq!(root, ZERO_HASH);
    }

    #[test]
    fn two_leaves_sharing_a_long_prefix() {
        let a = [0u8; 32];
        let mut b = [0u8; 32];
        b[31] = 1; // differs only in the last bit
        let mut t = Tree::new();
        let root = t.apply(&BTreeMap::from([(a, Some(v(1))), (b, Some(v(2)))]));
        let mut expected = node_hash(&leaf_hash(&a, &v(1)), &leaf_hash(&b, &v(2)));
        for _ in 0..255 {
            expected = node_hash(&expected, &ZERO_HASH);
        }
        assert_eq!(root, expected);
        assert_eq!(root, reference_root(&t.model));
        // Deleting one leaf lifts the other back to the root.
        assert_eq!(t.apply(&BTreeMap::from([(b, None)])), leaf_hash(&a, &v(1)));
    }

    #[test]
    fn proofs_for_present_and_absent_keys() {
        let mut t = Tree::new();
        let batch: BTreeMap<Hash, Option<Hash>> = (0..300).map(|i| (k(i), Some(v(i)))).collect();
        let root = t.apply(&batch);
        let ver = t.version.unwrap();
        for i in 0..400 {
            let (val, proof) = get_with_proof(&t.store, ver, &k(i)).unwrap();
            if i < 300 {
                assert_eq!(val, Some(v(i)));
                assert!(proof.verify(&root, &k(i), Some(&v(i))));
                assert!(!proof.verify(&root, &k(i), Some(&v(i + 1))));
                assert!(!proof.verify(&root, &k(i), None));
            } else {
                assert_eq!(val, None);
                assert!(proof.verify(&root, &k(i), None));
                assert!(!proof.verify(&root, &k(i), Some(&v(i))));
            }
        }
    }

    #[test]
    fn old_versions_stay_readable_until_pruned_and_rollback_works() {
        let mut t = Tree::new();
        let r0 = t.apply(&(0..50).map(|i| (k(i), Some(v(i)))).collect());
        let r1 = t.apply(&(0..25).map(|i| (k(i), Some(v(i + 1000)))).collect());
        let (val, proof) = get_with_proof(&t.store, 0, &k(3)).unwrap();
        assert_eq!(val, Some(v(3)));
        assert!(proof.verify(&r0, &k(3), Some(&v(3))));
        let (val, _) = get_with_proof(&t.store, 1, &k(3)).unwrap();
        assert_eq!(val, Some(v(1003)));
        assert_ne!(r0, r1);

        let before = t.store.len();
        t.store.prune(1);
        assert!(t.store.len() < before);
        assert_eq!(get_with_proof(&t.store, 1, &k(3)).unwrap().0, Some(v(1003)));

        t.store.rollback(Some(0));
        assert!(get_with_proof(&t.store, 1, &k(3)).is_err());
    }

    #[test]
    fn stale_versions_must_increase() {
        let mut t = Tree::new();
        t.apply(&BTreeMap::from([(k(1), Some(v(1)))]));
        assert_eq!(apply_batch(&t.store, Some(0), 0, &BTreeMap::new()), Err(StateError::VersionNotIncreasing));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// The tree root equals the definition after any sequence of batches, and every key's
        /// proof verifies.
        #[test]
        fn tree_matches_reference(batches in prop::collection::vec(
            prop::collection::btree_map(0u32..200, prop::option::of(0u32..1000), 0..40), 1..8)) {
            let mut t = Tree::new();
            for b in &batches {
                let batch: BTreeMap<Hash, Option<Hash>> = b.iter().map(|(key, val)| (k(*key), val.map(v))).collect();
                let root = t.apply(&batch);
                prop_assert_eq!(root, reference_root(&t.model));
            }
            let root = reference_root(&t.model);
            let ver = t.version.unwrap();
            for i in 0u32..200 {
                let (val, proof) = get_with_proof(&t.store, ver, &k(i)).unwrap();
                prop_assert_eq!(val, t.model.get(&k(i)).copied());
                prop_assert!(proof.verify(&root, &k(i), val.as_ref()));
            }
        }

        /// Splitting the same changes into different batches gives the same root.
        #[test]
        fn root_is_independent_of_batching(entries in prop::collection::btree_map(0u32..500, 0u32..1000, 1..80), cut in 0usize..80) {
            let all: Vec<(Hash, Option<Hash>)> = entries.iter().map(|(a, b)| (k(*a), Some(v(*b)))).collect();
            let cut = cut.min(all.len());
            let mut one = Tree::new();
            let r1 = one.apply(&all.iter().copied().collect());
            let mut two = Tree::new();
            two.apply(&all[..cut].iter().copied().collect());
            let r2 = two.apply(&all[cut..].iter().copied().collect());
            prop_assert_eq!(r1, r2);
        }
    }
}
