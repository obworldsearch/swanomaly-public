//! State snapshots (§6.18): every 10,000 blocks the node writes its full state with the block it
//! belongs to; a snapshot is accepted only if the state rebuilt from it has that block's
//! `state_root`.

use std::path::{Path, PathBuf};

use borsh::{BorshDeserialize, BorshSerialize};

use swanomaly_primitives::hash::{Hash, encode};
use swanomaly_state::{StateKey, Store};

use crate::chain::Chain;
use crate::db::ChainStore;

/// A full state at one block.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Snapshot {
    /// Height of the block.
    pub height: u64,
    /// Hash of the block.
    pub block_hash: Hash,
    /// Its state root.
    pub state_root: Hash,
    /// Every state entry, in key order.
    pub entries: Vec<(StateKey, Vec<u8>)>,
}

/// Snapshot failures.
#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    /// File system failure.
    #[error("snapshot file: {0}")]
    Io(#[from] std::io::Error),
    /// The file does not decode.
    #[error("snapshot does not decode")]
    Decode,
    /// The rebuilt state root differs from the recorded one.
    #[error("snapshot state root mismatch")]
    RootMismatch,
}

impl Snapshot {
    /// The state at the chain's tip.
    #[must_use]
    pub fn of<S: ChainStore>(chain: &Chain<S>) -> Snapshot {
        Snapshot {
            height: chain.height(),
            block_hash: chain.tip_hash(),
            state_root: chain.tip().state_root,
            entries: chain.store().entries().map(|(k, v)| (k.clone(), v.clone())).collect(),
        }
    }

    /// Rebuilds the state and checks it against the recorded root.
    pub fn verify(&self) -> Result<Store, SnapshotError> {
        let store = Store::from_values(self.entries.iter().cloned().collect()).map_err(|_| SnapshotError::Decode)?;
        if store.root() == self.state_root { Ok(store) } else { Err(SnapshotError::RootMismatch) }
    }

    /// Writes `<dir>/<height>.snap`.
    pub fn write(&self, dir: &Path) -> Result<PathBuf, SnapshotError> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{}.snap", self.height));
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, encode(self).map_err(|_| SnapshotError::Decode)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }

    /// Reads a snapshot file.
    pub fn read(path: &Path) -> Result<Snapshot, SnapshotError> {
        Snapshot::try_from_slice(&std::fs::read(path)?).map_err(|_| SnapshotError::Decode)
    }
}

/// Tag of snapshot chunk hashes (node protocol, not consensus).
pub const CHUNK_TAG: &str = "swanomaly/v1/snapshot-chunk";

/// Hash of one snapshot chunk.
#[must_use]
pub fn chunk_hash(data: &[u8]) -> Hash {
    swanomaly_primitives::hash::tagged_hash(CHUNK_TAG, data)
}

/// Size of the fixed header of a snapshot file: height, block hash, state root.
const FILE_HEADER: usize = 8 + 32 + 32;

/// The offer for a snapshot file: the block it belongs to and the hash of every chunk.
pub fn offer(path: &Path) -> Result<swanomaly_p2p::SnapshotOffer, SnapshotError> {
    let bytes = std::fs::read(path)?;
    let head = bytes.get(..FILE_HEADER).ok_or(SnapshotError::Decode)?;
    let (height, rest) = head.split_at(8);
    let (block_hash, state_root) = rest.split_at(32);
    Ok(swanomaly_p2p::SnapshotOffer {
        height: u64::from_le_bytes(height.try_into().map_err(|_| SnapshotError::Decode)?),
        block_hash: block_hash.try_into().map_err(|_| SnapshotError::Decode)?,
        state_root: state_root.try_into().map_err(|_| SnapshotError::Decode)?,
        size: u64::try_from(bytes.len()).map_err(|_| SnapshotError::Decode)?,
        chunk_hashes: bytes.chunks(swanomaly_p2p::SNAPSHOT_CHUNK).map(chunk_hash).collect(),
    })
}

/// Chunk `index` of a snapshot file (empty past the end).
pub fn read_chunk(path: &Path, index: u32) -> Result<Vec<u8>, SnapshotError> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let offset = u64::from(index) * swanomaly_p2p::SNAPSHOT_CHUNK as u64;
    if offset >= file.metadata()?.len() {
        return Ok(Vec::new());
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut data = Vec::with_capacity(swanomaly_p2p::SNAPSHOT_CHUNK);
    file.take(swanomaly_p2p::SNAPSHOT_CHUNK as u64).read_to_end(&mut data)?;
    Ok(data)
}

/// The snapshots a node serves, with offers computed once per file.
#[derive(Debug, Default)]
pub struct SnapshotIndex {
    offers: std::collections::BTreeMap<u64, (u64, swanomaly_p2p::SnapshotOffer)>,
}

impl SnapshotIndex {
    /// Offers for every `<height>.snap` in `dir`, newest first; files whose size changed are
    /// hashed again.
    pub fn offers(&mut self, dir: &Path) -> Vec<swanomaly_p2p::SnapshotOffer> {
        let mut seen = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(height) = path
                .extension()
                .filter(|e| *e == "snap")
                .and(path.file_stem())
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u64>().ok())
            else {
                continue;
            };
            let Ok(len) = entry.metadata().map(|m| m.len()) else { continue };
            seen.insert(height);
            if self.offers.get(&height).is_some_and(|(l, _)| *l == len) {
                continue;
            }
            match offer(&path) {
                Ok(o) if o.height == height => {
                    self.offers.insert(height, (len, o));
                }
                Ok(_) | Err(_) => tracing::warn!(path = %path.display(), "snapshot file not served"),
            }
        }
        self.offers.retain(|h, _| seen.contains(h));
        self.offers.values().rev().map(|(_, o)| o.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_and_chunks_cover_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let entries = (0u32..30_000)
            .map(|i| (StateKey::table(i), vec![u8::try_from(i % 251).unwrap(); 40]))
            .collect::<std::collections::BTreeMap<_, _>>();
        let store = Store::from_values(entries.clone()).unwrap();
        let snap = Snapshot {
            height: 7,
            block_hash: [3; 32],
            state_root: store.root(),
            entries: entries.into_iter().collect(),
        };
        let path = snap.write(dir.path()).unwrap();
        let o = offer(&path).unwrap();
        assert_eq!((o.height, o.block_hash, o.state_root), (7, [3; 32], store.root()));
        assert!(o.chunk_hashes.len() >= 2, "a multi-chunk file");
        let mut bytes = Vec::new();
        for (i, h) in o.chunk_hashes.iter().enumerate() {
            let chunk = read_chunk(&path, u32::try_from(i).unwrap()).unwrap();
            assert_eq!(chunk_hash(&chunk), *h);
            bytes.extend(chunk);
        }
        assert_eq!(read_chunk(&path, u32::try_from(o.chunk_hashes.len()).unwrap()).unwrap(), Vec::<u8>::new());
        assert_eq!(Snapshot::try_from_slice(&bytes).unwrap(), snap);
        let mut index = SnapshotIndex::default();
        assert_eq!(index.offers(dir.path()), vec![o]);
        std::fs::write(dir.path().join("junk.snap"), b"x").unwrap();
        assert_eq!(index.offers(dir.path()).len(), 1, "unparsable names are ignored");
    }
}
