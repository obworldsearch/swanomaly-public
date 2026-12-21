//! Real-data training tasks (ADR 0146, `TASK_VERSION_REAL`).
//!
//! A real-data task trains the integer model of an AI table on **records of public measurements** instead of runs of the table's
//! simulator. The records live in one file per table, format `RDS1` (see `tools/real-data/build_datasets.py`): integers only, the
//! features already standardised to the model's input range, a label, and a split into a training part and a held-out part that is
//! fixed by the file. The BLAKE3 hash of every file is pinned in this crate ([`PINNED`]): a node refuses a file whose hash differs,
//! and a block whose step cannot be computed because the file is missing is invalid, never silently skipped.
//!
//! The record of a seed is a pure function of the seed and the file: `index = first 8 bytes of the seed (little endian) % n`. The
//! training seeds are fixed by the parent block (ADR 0142) so a miner cannot choose records; the held-out seeds only ever read the
//! held-out part, the training seeds only the training part. A record may be drawn many times over the life of the chain.
//!
//! What this does not do: it does not make the model a forecaster, it does not change what the chain accepts or pays, and it claims
//! nothing about the table's simulator. Everything here is integer arithmetic.

use std::sync::{Arc, OnceLock};

use swanomaly_primitives::hash::{Hash, tagged_hash};

use crate::chain::{Heldout, Step, heldout_sums_with, train_step_with};
use crate::intnet::Model;

/// Magic bytes of a dataset file.
pub const MAGIC: [u8; 4] = *b"RDS1";
/// Domain tag of the hash that pins a dataset file.
pub const HASH_TAG: &str = "swanomaly/v1/real-data";
/// Size of the file header: magic, table id u32, features u16, padding u16, training records u32, held-out records u32.
const HEADER: usize = 4 + 4 + 2 + 2 + 4 + 4;

/// Why a dataset file was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealDataError {
    /// Wrong magic, truncated, trailing bytes, or a label that is not 0 or 1.
    Malformed,
    /// The file is for another table, or has another number of features than the task.
    WrongTable,
    /// The hash of the file is not the pinned hash of its table.
    WrongHash,
    /// The table has no real-data task.
    NoTask,
    /// A part of the file is empty.
    Empty,
}

/// One table's real-data task: table id, number of features, and the pinned hash of its file (`tagged_hash(HASH_TAG, bytes)`).
#[derive(Debug, Clone, Copy)]
pub struct Pinned {
    /// Table id.
    pub table_id: u32,
    /// Features per record.
    pub dim: usize,
    /// Pinned hash of the file.
    pub hash: Hash,
}

/// A parsed dataset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dataset {
    table_id: u32,
    dim: usize,
    n_train: usize,
    n_held: usize,
    features: Vec<i32>,
    labels: Vec<bool>,
    hash: Hash,
}

impl Dataset {
    /// Parses a file of format `RDS1`. The hash is computed here but not checked against a pin (see [`install`]).
    ///
    /// # Errors
    /// [`RealDataError::Malformed`] when the layout is wrong, [`RealDataError::Empty`] when a part has no record.
    pub fn parse(bytes: &[u8]) -> Result<Self, RealDataError> {
        if bytes.len() < HEADER || bytes[..4] != MAGIC {
            return Err(RealDataError::Malformed);
        }
        let u32_at = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let table_id = u32_at(4);
        let dim = usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
        let n_train = usize::try_from(u32_at(12)).map_err(|_| RealDataError::Malformed)?;
        let n_held = usize::try_from(u32_at(16)).map_err(|_| RealDataError::Malformed)?;
        if dim == 0 || bytes[10] != 0 || bytes[11] != 0 {
            return Err(RealDataError::Malformed);
        }
        if n_train == 0 || n_held == 0 {
            return Err(RealDataError::Empty);
        }
        let record = dim.checked_mul(4).and_then(|v| v.checked_add(1)).ok_or(RealDataError::Malformed)?;
        let total = n_train.checked_add(n_held).and_then(|n| n.checked_mul(record)).ok_or(RealDataError::Malformed)?;
        if bytes.len() != HEADER + total {
            return Err(RealDataError::Malformed);
        }
        let mut features = Vec::with_capacity((n_train + n_held) * dim);
        let mut labels = Vec::with_capacity(n_train + n_held);
        for r in bytes[HEADER..].chunks_exact(record) {
            for f in r[..dim * 4].as_chunks::<4>().0 {
                features.push(i32::from_le_bytes(*f));
            }
            match r[dim * 4] {
                0 => labels.push(false),
                1 => labels.push(true),
                _ => return Err(RealDataError::Malformed),
            }
        }
        Ok(Self { table_id, dim, n_train, n_held, features, labels, hash: tagged_hash(HASH_TAG, bytes) })
    }

    /// The table this file is for.
    #[must_use]
    pub fn table_id(&self) -> u32 {
        self.table_id
    }

    /// Features per record.
    #[must_use]
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Records of the training part.
    #[must_use]
    pub fn train_len(&self) -> usize {
        self.n_train
    }

    /// Records of the held-out part.
    #[must_use]
    pub fn held_len(&self) -> usize {
        self.n_held
    }

    /// The hash of the file.
    #[must_use]
    pub fn hash(&self) -> Hash {
        self.hash
    }

    fn record(&self, index: usize) -> (Vec<i32>, bool) {
        (self.features[index * self.dim..(index + 1) * self.dim].to_vec(), self.labels[index])
    }

    fn pick(seed: &Hash, n: usize) -> usize {
        let v = u64::from_le_bytes([seed[0], seed[1], seed[2], seed[3], seed[4], seed[5], seed[6], seed[7]]);
        // `n` is below 2^32 (it came from a u32), so the remainder always fits a usize.
        usize::try_from(v % (n as u64)).unwrap_or(0)
    }

    /// The held-out record number `i` (for measurements: a step only ever reaches records through seeds).
    #[must_use]
    pub fn held_example_at(&self, i: usize) -> (Vec<i32>, bool) {
        self.record(self.n_train + i)
    }

    /// The training record number `i` (for measurements and for the cross-check of the training part: a step only ever reaches records
    /// through seeds).
    #[must_use]
    pub fn train_example_at(&self, i: usize) -> (Vec<i32>, bool) {
        self.record(i)
    }

    /// The share of positive labels in the training part, as a Q16 probability.
    #[must_use]
    pub fn train_rate_q16(&self) -> i64 {
        let positives = self.labels[..self.n_train].iter().filter(|l| **l).count() as u64;
        i64::try_from(positives * 65_536 / self.n_train as u64).unwrap_or(0)
    }

    /// The training record of `seed` (drawn from the training part only).
    #[must_use]
    pub fn train_example(&self, seed: &Hash) -> (Vec<i32>, bool) {
        self.record(Self::pick(seed, self.n_train))
    }

    /// The held-out record of `seed` (drawn from the held-out part only).
    #[must_use]
    pub fn held_example(&self, seed: &Hash) -> (Vec<i32>, bool) {
        self.record(self.n_train + Self::pick(seed, self.n_held))
    }
}

/// The real-data tasks of this build and the pinned hash of each file. A table that is not here has only its simulator task.
/// The hashes are `tagged_hash(HASH_TAG, file bytes)`, printed by `examples/real_data_hash.rs`.
pub const PINNED: [Pinned; 9] = [
    Pinned {
        table_id: 1_003,
        dim: 7,
        hash: [
            0xf4, 0x65, 0x3d, 0x47, 0x08, 0x3f, 0x8b, 0x5c, 0x8f, 0x56, 0x0c, 0xd7, 0x7e, 0x66, 0x18, 0xfb, 0x7a, 0xc1,
            0x41, 0xf9, 0xfe, 0x85, 0x04, 0x07, 0x85, 0x0e, 0xdd, 0xfa, 0xa0, 0xbd, 0x1a, 0x6d,
        ],
    },
    Pinned {
        table_id: 1_004,
        dim: 5,
        hash: [
            0x0d, 0xfe, 0xa6, 0xf9, 0xe4, 0xf0, 0x4b, 0x52, 0xdd, 0xe9, 0xc3, 0xef, 0x38, 0x45, 0x34, 0xaf, 0xc6, 0x60,
            0xaf, 0xa1, 0xce, 0x03, 0x35, 0x2b, 0xdc, 0x41, 0xf9, 0x57, 0x2d, 0xbe, 0xd0, 0x9e,
        ],
    },
    Pinned {
        table_id: 4_001,
        dim: 8,
        hash: [
            0x1c, 0xcf, 0x9e, 0x4f, 0x28, 0x95, 0x21, 0xb8, 0x12, 0x2e, 0x91, 0x7c, 0x90, 0xdc, 0x2d, 0xbd, 0x90, 0xdc,
            0x3a, 0x26, 0x10, 0x21, 0xf4, 0x26, 0xd7, 0x26, 0x00, 0x40, 0x6a, 0x34, 0x00, 0x47,
        ],
    },
    Pinned {
        table_id: 8_002,
        dim: 3,
        hash: [
            0x7d, 0xc6, 0x44, 0x96, 0xf7, 0x14, 0x91, 0x7d, 0x80, 0x6a, 0xe3, 0x8b, 0xd6, 0x57, 0xde, 0xfd, 0x21, 0x3f,
            0x85, 0x2c, 0x18, 0x04, 0xb1, 0x67, 0x63, 0xa0, 0xa0, 0x60, 0x36, 0xb0, 0x2b, 0x53,
        ],
    },
    Pinned {
        // SPA-06 (ADR 0155): the NASA TESS Objects of Interest, planet or false positive, task T of
        // an internal working paper Not the physics of superflares; credit the NASA Exoplanet Archive.
        table_id: 8_006,
        dim: 10,
        hash: [
            0x3a, 0xba, 0xcf, 0x1a, 0x5a, 0x4b, 0x64, 0x6f, 0x9a, 0xf4, 0x03, 0x89, 0x58, 0x42, 0xbe, 0x4c, 0x1c, 0xd3,
            0x15, 0x26, 0x51, 0xf9, 0x7c, 0x27, 0x02, 0xcd, 0x62, 0x54, 0x5b, 0x01, 0x28, 0x4b,
        ],
    },
    Pinned {
        table_id: 9_001,
        dim: 5,
        hash: [
            0xd4, 0x34, 0x28, 0x07, 0xe5, 0x26, 0x6e, 0x89, 0x4a, 0xe5, 0x9e, 0x00, 0x65, 0x7e, 0x21, 0x2a, 0x9b, 0xfc,
            0x76, 0x21, 0x88, 0xa0, 0x9a, 0xbd, 0x29, 0x2b, 0xe4, 0x46, 0x4e, 0x33, 0x7f, 0xcb,
        ],
    },
    Pinned {
        // SWX-04 (ADR 0166): the NASA Kepler Objects of Interest cumulative table, confirmed planet or false positive, file F0 of
        // an internal working paper built at id 9004. A vetting task on public candidates, not the
        // physics of an ionospheric blackout; credit the NASA Exoplanet Archive.
        table_id: 9_004,
        dim: 10,
        hash: [
            0x64, 0xee, 0xc7, 0x05, 0x36, 0x42, 0x9f, 0xc1, 0x76, 0xe8, 0x74, 0xff, 0x2f, 0x6d, 0xb2, 0x45, 0x19, 0x20,
            0x78, 0x24, 0xc8, 0x71, 0x56, 0xca, 0xf3, 0x67, 0x27, 0x43, 0x41, 0xab, 0x9c, 0x82,
        ],
    },
    Pinned {
        table_id: 15_001,
        dim: 6,
        hash: [
            0x44, 0xc9, 0x05, 0xd3, 0x66, 0x7d, 0xf3, 0x5a, 0x7b, 0x79, 0x8f, 0xbb, 0xcf, 0xfc, 0x17, 0x1d, 0x8f, 0x33,
            0x61, 0xc8, 0xfa, 0x15, 0x34, 0xe2, 0x8c, 0x39, 0xc8, 0x92, 0x08, 0x7d, 0xc4, 0xed,
        ],
    },
    Pinned {
        // PHY-12 v3 (ADR 0154): CMS 2012 Run2012B and Run2012C dimuon records, task B of
        // an internal working paper (the 2010 file of the first version is no longer pinned).
        table_id: 23_012,
        dim: 8,
        hash: [
            0x81, 0xd9, 0xd9, 0xc7, 0x2a, 0x63, 0xaf, 0x61, 0xa4, 0x51, 0xdf, 0x2f, 0x69, 0x9b, 0xac, 0xcc, 0x63, 0x90,
            0x20, 0xb6, 0xc8, 0xf4, 0xad, 0x3d, 0xcb, 0x68, 0x06, 0x8a, 0x01, 0x95, 0xa8, 0x5d,
        ],
    },
];

/// The number of features of the real-data task of `table_id`, if it has one.
#[must_use]
pub fn real_dim(table_id: u32) -> Option<usize> {
    PINNED.iter().find(|p| p.table_id == table_id).map(|p| p.dim)
}

/// One slot per pinned file, so a new row of [`PINNED`] cannot leave a table without a slot.
static INSTALLED: [OnceLock<Arc<Dataset>>; PINNED.len()] = [const { OnceLock::new() }; PINNED.len()];

/// Installs a dataset for its table: the table must have a real-data task, the file the right number of features and the pinned hash.
/// Installing the same file twice is fine.
///
/// # Errors
/// See [`RealDataError`].
pub fn install(dataset: Dataset) -> Result<(), RealDataError> {
    let slot = PINNED.iter().position(|p| p.table_id == dataset.table_id).ok_or(RealDataError::NoTask)?;
    if dataset.dim != PINNED[slot].dim {
        return Err(RealDataError::WrongTable);
    }
    if dataset.hash != PINNED[slot].hash {
        return Err(RealDataError::WrongHash);
    }
    let _ = INSTALLED[slot].set(Arc::new(dataset));
    Ok(())
}

/// The installed dataset of `table_id`, if any.
#[must_use]
pub fn installed(table_id: u32) -> Option<Arc<Dataset>> {
    let slot = PINNED.iter().position(|p| p.table_id == table_id)?;
    INSTALLED[slot].get().cloned()
}

/// Reads the dataset files of a directory (`<table id>.rds` for every real-data table) and installs them.
///
/// # Errors
/// The first file that is missing, unreadable or refused. A node whose genesis uses a real-data task must stop here.
pub fn install_dir(dir: &std::path::Path) -> Result<(), String> {
    for p in &PINNED {
        let path = dir.join(format!("{}.rds", p.table_id));
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let ds = Dataset::parse(&bytes).map_err(|e| format!("{}: {e:?}", path.display()))?;
        install(ds).map_err(|e| format!("{}: {e:?}", path.display()))?;
    }
    Ok(())
}

/// One step of a real-data task against `dataset`: the held-out sums of `step.model` on the held-out seeds, then the model after the
/// gradient of the training seeds. `None` when the model does not fit the file.
#[must_use]
pub fn step_with(dataset: &Dataset, step: &Step<'_>) -> Option<(Model, Heldout)> {
    if step.model.shape().dim != dataset.dim {
        return None;
    }
    let scored = heldout_sums_with(step.model, step.heldout, step.baseline_q16, &|s| Some(dataset.held_example(s)));
    let (next, _) = train_step_with(step.model, step.train, step.lr, step.clip, &|s| Some(dataset.train_example(s)));
    Some((next, scored))
}

/// The step of the installed dataset of `table_id`; `None` when the table has no real-data task, no installed file, or the model does
/// not fit.
#[must_use]
pub fn step_for_real_table(table_id: u32, step: &Step<'_>) -> Option<(Model, Heldout)> {
    let dataset = installed(table_id)?;
    step_with(&dataset, step)
}
