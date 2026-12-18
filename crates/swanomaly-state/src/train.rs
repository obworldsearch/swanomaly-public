//! The training step of a block (ADR 0142).
//!
//! The state crate holds no simulator and no network code. A node gives it a [`ModelTrainer`]: given the model of a table, the training
//! seeds and the held-out seeds this module derives from the chain, it simulates the runs, computes the integer gradient, applies the
//! update and scores the model on the held-out runs. Everything here is integer arithmetic; this module only fixes which seeds are
//! used, where the results go in state and when a score window closes. The state root of the block commits to all of it.
//!
//! Seeds (fixed-size little-endian encodings, domain-separated BLAKE3 as everywhere else in the protocol):
//!
//! - `train_seed(i)   = H("swanomaly/v1/train",   parent_hash[32] || height u64 || table_id u32 || i u32)`, `i < K`;
//! - `heldout_seed(j) = H("swanomaly/v1/heldout", hash_of_block(height - 720)[32] || height u64 || table_id u32 || j u32)`, `j < H`,
//!   only when `height >= 720`.

use swanomaly_primitives::hash::{Hash, tagged_hash_parts, tagged_xof};
use swanomaly_primitives::params::TRAIN_WINDOW_BLOCKS;
use swanomaly_primitives::state::{FrozenScore, HeldoutRecord, ModelParams, ModelRecord};

/// Tag of the training seeds of a block step.
pub const TRAIN_SEED_TAG: &str = "swanomaly/v1/train";
/// Tag of the held-out seeds of a block.
pub const HELDOUT_SEED_TAG: &str = "swanomaly/v1/heldout";
/// Tag of the stand-in trainer's digest (tests and tools only).
const STAND_IN_TAG: &str = "swanomaly/v1/train-stand-in";
const STAND_IN_WEIGHT_TAG: &str = "swanomaly/v1/train-stand-in/weights";

/// The seed of training run `index` of the step of block `height` on `table_id`, built on `parent_hash`.
#[must_use]
pub fn train_seed(parent_hash: &Hash, height: u64, table_id: u32, index: u32) -> Hash {
    tagged_hash_parts(
        TRAIN_SEED_TAG,
        &[parent_hash, &height.to_le_bytes(), &table_id.to_le_bytes(), &index.to_le_bytes()],
    )
}

/// The seed of held-out run `index` of block `height` on `table_id`, anchored on the hash of block `height - 720`.
#[must_use]
pub fn heldout_seed(anchor: &Hash, height: u64, table_id: u32, index: u32) -> Hash {
    tagged_hash_parts(HELDOUT_SEED_TAG, &[anchor, &height.to_le_bytes(), &table_id.to_le_bytes(), &index.to_le_bytes()])
}

/// What a trainer is asked for one step.
#[derive(Debug, Clone, Copy)]
pub struct TrainRequest<'a> {
    /// Table of the block.
    pub table_id: u32,
    /// Version of the training task of the model.
    pub task_version: u32,
    /// Input features of the model.
    pub dim: u16,
    /// Hidden units of the model.
    pub hidden: u16,
    /// The weights before the step.
    pub weights: &'a [i32],
    /// Fixed parameters of the model (learning rate, clip, baseline).
    pub params: &'a ModelParams,
    /// Training seeds, `K` of them.
    pub train_seeds: &'a [Hash],
    /// Held-out seeds, `H` of them or none.
    pub heldout_seeds: &'a [Hash],
    /// The hash of the dataset file the genesis bound to this table's model (ADR 0149 part C), if any: a trainer on a real-data task
    /// refuses a step when the file it has is not this one.
    pub data_hash: Option<Hash>,
}

/// Squared-error sums of the held-out runs scored with the model as it was before the step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeldoutSums {
    /// Sum of squared errors of the model (Q32).
    pub score_num: u128,
    /// Sum of squared errors of the constant baseline (Q32).
    pub baseline_num: u128,
    /// Runs scored.
    pub n: u32,
}

/// What a trainer returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trained {
    /// The weights after the step.
    pub weights: Vec<i32>,
    /// The held-out sums of the model before the step.
    pub heldout: HeldoutSums,
}

/// Why a step could not be computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TrainError {
    /// The node has no training task for this table version.
    #[error("no training task for this table")]
    NoTask,
    /// The task failed on these inputs (a shape that does not fit, or no run completed).
    #[error("the training step failed")]
    Failed,
    /// The dataset file of this node is not the one the genesis binds to the model (ADR 0149 part C), or the genesis binds none.
    #[error("the dataset is not the one the genesis binds")]
    WrongData,
}

/// Runs the training task of a table (supplied by the node).
pub trait ModelTrainer: Send + Sync {
    /// One step of the model of `request.table_id`.
    fn train(&self, request: &TrainRequest<'_>) -> Result<Trained, TrainError>;
}

/// A stand-in trainer for tests, the network simulation and the differential corpus: the new weights and the held-out sums are a
/// hash of every input, so a node that feeds it other seeds, other weights or other parameters gets another state root. It is defined
/// identically in `spec-exec/swanomaly_spec/train.py`. It is never a consensus path of a node: the node trains with
/// the integer model of `swanomaly-mined-train`.
#[derive(Debug, Clone, Copy, Default)]
pub struct StandInTrainer;

impl StandInTrainer {
    fn digest(request: &TrainRequest<'_>) -> Hash {
        let mut weights = Vec::with_capacity(request.weights.len() * 4);
        for w in request.weights {
            weights.extend_from_slice(&w.to_le_bytes());
        }
        let mut seeds = Vec::with_capacity((request.train_seeds.len() + request.heldout_seeds.len()) * 32);
        for s in request.train_seeds.iter().chain(request.heldout_seeds) {
            seeds.extend_from_slice(s);
        }
        let counts = [
            u32::try_from(request.train_seeds.len()).unwrap_or(u32::MAX),
            u32::try_from(request.heldout_seeds.len()).unwrap_or(u32::MAX),
        ];
        tagged_hash_parts(
            STAND_IN_TAG,
            &[
                &request.table_id.to_le_bytes(),
                &request.task_version.to_le_bytes(),
                &request.dim.to_le_bytes(),
                &request.hidden.to_le_bytes(),
                &request.params.lr_q16.to_le_bytes(),
                &request.params.clip.to_le_bytes(),
                &request.params.baseline_q16.to_le_bytes(),
                &weights,
                &counts[0].to_le_bytes(),
                &counts[1].to_le_bytes(),
                &seeds,
            ],
        )
    }
}

impl ModelTrainer for StandInTrainer {
    fn train(&self, request: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        let d = StandInTrainer::digest(request);
        let mut noise = vec![0u8; request.weights.len()];
        tagged_xof(STAND_IN_WEIGHT_TAG, &[&d]).fill(&mut noise);
        let weights = request.weights.iter().zip(&noise).map(|(w, b)| w.saturating_add(i32::from(*b) - 128)).collect();
        let word = |at: usize| {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&d[at..at + 8]);
            u128::from(u64::from_le_bytes(bytes))
        };
        let n = u32::try_from(request.heldout_seeds.len()).unwrap_or(u32::MAX);
        let heldout =
            if n == 0 { HeldoutSums::default() } else { HeldoutSums { score_num: word(0), baseline_num: word(8), n } };
        Ok(Trained { weights, heldout })
    }
}

/// Adds the held-out sums of one block to the open window of a table. `version` is the model version the sums were scored with.
/// `None` when a sum would overflow (corrupt state).
#[must_use]
pub fn accumulate(record: &HeldoutRecord, sums: &HeldoutSums, version: u64) -> Option<HeldoutRecord> {
    if sums.n == 0 {
        return Some(*record);
    }
    let mut next = *record;
    if record.n == 0 {
        next.first_version = version;
    }
    next.score_num = record.score_num.checked_add(sums.score_num)?;
    next.baseline_num = record.baseline_num.checked_add(sums.baseline_num)?;
    next.n = record.n.checked_add(u64::from(sums.n))?;
    Some(next)
}

/// Closes the window of a held-out record: a window with scored runs is frozen with the model version at close, and the next window
/// opens empty. A window with no scored run leaves the last frozen record as it was.
#[must_use]
pub fn close_window(record: &HeldoutRecord, model: &ModelRecord) -> HeldoutRecord {
    let frozen = if record.n > 0 {
        Some(FrozenScore {
            window: record.window,
            first_version: record.first_version,
            model_version: model.version,
            score_num: record.score_num,
            baseline_num: record.baseline_num,
            n: record.n,
        })
    } else {
        record.frozen
    };
    HeldoutRecord { window: record.window.saturating_add(1), frozen, ..HeldoutRecord::default() }
}

/// Whether block `height` is the last block of a held-out window.
#[must_use]
pub fn closes_window(height: u64) -> bool {
    (height + 1).is_multiple_of(TRAIN_WINDOW_BLOCKS)
}

/// The window block `height` belongs to.
#[must_use]
pub fn window_of(height: u64) -> u64 {
    height / TRAIN_WINDOW_BLOCKS
}
