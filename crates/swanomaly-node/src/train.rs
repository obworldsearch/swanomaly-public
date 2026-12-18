//! The node's training step (ADR 0142): the integer model of `swanomaly-mined-train` behind the state crate's [`ModelTrainer`].
//!
//! For every block of an AI table past `training_start_height` the node simulates the training seeds the chain derived, adds up the
//! integer gradients, clips the mean, applies it, and scores the model as it was on the held-out seeds. Nothing here is a float, and
//! nothing here is the committee's or a hub's: every node and every miner's node computes the same step and the block's state root
//! commits to it.

use swanomaly_mined_train::chain::{AI_TABLES, Step, TASK_VERSION, TASK_VERSION_REAL, initial_model, step_for_table};
use swanomaly_mined_train::intnet::{Model, Shape};
use swanomaly_primitives::hash::{Hash, tagged_hash_parts};
use swanomaly_primitives::params::{
    MODEL_MAX_HIDDEN, TRAIN_BASELINE_Q16_DEFAULT, TRAIN_CLIP_DEFAULT, TRAIN_H_DEFAULT, TRAIN_K_DEFAULT, TRAIN_K_MAX,
    TRAIN_LR_Q16_DEFAULT,
};
use swanomaly_primitives::state::ModelParams;
use swanomaly_state::genesis::{ModelGenesis, TrainingGenesis};
use swanomaly_state::train::{HeldoutSums, ModelTrainer, TrainError, TrainRequest, Trained};

/// Trains with the eight tasks of this build (ADR 0130, ADR 0142).
#[derive(Debug, Clone, Copy, Default)]
pub struct ReferenceTrainer;

impl ModelTrainer for ReferenceTrainer {
    fn train(&self, request: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        if swanomaly_mined_train::chain::task_dim(request.table_id, request.task_version).is_none() {
            return Err(TrainError::NoTask);
        }
        // ADR 0149 part C: on the real-data task the file this node has must be the one the genesis bound to the model.
        if request.task_version == TASK_VERSION_REAL {
            let installed = swanomaly_mined_train::real::installed(request.table_id);
            if installed.is_none_or(|ds| request.data_hash != Some(ds.hash())) {
                return Err(TrainError::WrongData);
            }
        }
        let shape = Shape { dim: usize::from(request.dim), hidden: usize::from(request.hidden) };
        let model = Model::from_weights(shape, request.weights.to_vec()).ok_or(TrainError::Failed)?;
        let step = Step {
            model: &model,
            train: request.train_seeds,
            heldout: request.heldout_seeds,
            lr: request.params.lr_q16,
            clip: request.params.clip,
            baseline_q16: request.params.baseline_q16,
        };
        let (next, scored) = step_for_table(request.table_id, request.task_version, &step).ok_or(TrainError::Failed)?;
        Ok(Trained {
            weights: next.weights().to_vec(),
            heldout: HeldoutSums { score_num: scored.score_num, baseline_num: scored.baseline_num, n: scored.n },
        })
    }
}

/// Steps a [`MemoTrainer`] keeps.
const MEMO_STEPS: usize = 8;
/// A step slower than this is written to the log.
const SLOW_STEP: std::time::Duration = std::time::Duration::from_millis(300);

/// A trainer that remembers its last steps. A step is a pure function of its request (table, weights, parameters and seeds), and the
/// node asks for the same one many times: once per miner address for every template built on a tip, and once more when the block that
/// was mined from one of them comes back to be validated. Each is the simulation of the whole set of training and held-out seeds, about
/// a second on the busiest tables; this keeps the node lock for one such step per tip, not one per template. The answer is the one the
/// inner trainer gives, so no state root changes.
pub struct MemoTrainer<T> {
    inner: T,
    done: std::sync::Mutex<Vec<(Hash, Trained)>>,
}

impl<T: ModelTrainer> MemoTrainer<T> {
    /// Wraps `inner`.
    #[must_use]
    pub fn new(inner: T) -> MemoTrainer<T> {
        MemoTrainer { inner, done: std::sync::Mutex::new(Vec::new()) }
    }

    fn key(request: &TrainRequest<'_>) -> Hash {
        let weights: Vec<u8> = request.weights.iter().flat_map(|w| w.to_le_bytes()).collect();
        let seeds: Vec<u8> =
            request.train_seeds.iter().chain(request.heldout_seeds).flat_map(|s| s.iter().copied()).collect();
        let counts = [request.train_seeds.len() as u64, request.heldout_seeds.len() as u64];
        tagged_hash_parts(
            "swanomaly/node/memo-trainer/v1",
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
                request.data_hash.as_ref().map_or(&[][..], |h| &h[..]),
            ],
        )
    }
}

impl<T: ModelTrainer> ModelTrainer for MemoTrainer<T> {
    fn train(&self, request: &TrainRequest<'_>) -> Result<Trained, TrainError> {
        let key = Self::key(request);
        if let Ok(done) = self.done.lock()
            && let Some((_, trained)) = done.iter().find(|(k, _)| *k == key)
        {
            return Ok(trained.clone());
        }
        let started = std::time::Instant::now();
        let trained = self.inner.train(request)?;
        if started.elapsed() > SLOW_STEP {
            tracing::warn!(
                table_id = request.table_id,
                took_ms = crate::service::millis(started.elapsed()),
                "slow training step"
            );
        }
        if let Ok(mut done) = self.done.lock() {
            if done.len() >= MEMO_STEPS {
                done.remove(0);
            }
            done.push((key, trained.clone()));
        }
        Ok(trained)
    }
}

/// The training genesis of this build: one logistic model per AI table whose id is in `registered` (ADR 0142 point 5), with the default
/// `K`, `H`, learning rate, clip and baseline, training from `start_height` (0 trains from the first block; `TRAINING_OFF` never).
#[must_use]
pub fn default_training(start_height: u64, registered: impl Fn(u32) -> bool) -> TrainingGenesis {
    let models = AI_TABLES
        .iter()
        .filter(|(id, _)| registered(*id))
        .filter_map(|(id, dim)| {
            let initial = initial_model(*id, *dim, 0);
            Some(ModelGenesis {
                table_id: *id,
                task_version: TASK_VERSION,
                dim: u16::try_from(*dim).ok()?,
                hidden: 0,
                params: ModelParams {
                    k: TRAIN_K_DEFAULT,
                    h: TRAIN_H_DEFAULT,
                    lr_q16: TRAIN_LR_Q16_DEFAULT,
                    clip: TRAIN_CLIP_DEFAULT,
                    baseline_q16: TRAIN_BASELINE_Q16_DEFAULT,
                },
                weights: initial.weights().to_vec(),
                data_hash: None,
            })
        })
        .collect();
    TrainingGenesis { start_height, models }
}

/// The tables whose model trains on real data (task version 2, ADR 0146) but whose dataset file is not installed in this process.
/// A node must not run with any: the step of such a table cannot be computed, so every block that draws it would be invalid.
#[must_use]
pub fn real_data_missing(models: impl IntoIterator<Item = (u32, u32)>) -> Vec<u32> {
    models
        .into_iter()
        .filter(|(id, version)| *version == TASK_VERSION_REAL && swanomaly_mined_train::real::installed(*id).is_none())
        .map(|(id, _)| id)
        .collect()
}

/// Moves the models of `training` whose table has an installed real-data file onto the real-data task (task version 2): its number of
/// features, the training base rate of the file as the held-out baseline, and the initial logistic weights. Returns the tables moved.
pub fn use_real_data(training: &mut TrainingGenesis) -> Vec<u32> {
    let mut moved = Vec::new();
    for m in &mut training.models {
        let Some(ds) = swanomaly_mined_train::real::installed(m.table_id) else { continue };
        let Ok(dim) = u16::try_from(ds.dim()) else { continue };
        m.task_version = TASK_VERSION_REAL;
        m.dim = dim;
        m.hidden = 0;
        m.params.baseline_q16 = ds.train_rate_q16();
        m.weights = initial_model(m.table_id, ds.dim(), 0).weights().to_vec();
        m.data_hash = Some(ds.hash());
        moved.push(m.table_id);
    }
    moved
}

/// What a genesis chooses for one table that goes onto its real-data file (ADR 0146): the layout, the records per step and the learning rate.
/// Every field is an existing genesis parameter with its existing bound; nothing here is a new rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealChoice {
    /// The AI table.
    pub table_id: u32,
    /// Hidden units (0: logistic), at most `MODEL_MAX_HIDDEN`.
    pub hidden: u16,
    /// Training records per block step, 1 to `TRAIN_K_MAX`.
    pub k: u16,
    /// Learning rate, Q16, above zero.
    pub lr_q16: i64,
}

/// Moves the models of the tables named in `choices` onto the real-data task (task version 2) with the layout, `K` and learning rate of
/// each choice, the training base rate of the file as the held-out baseline and the chain's initial weights for the layout. A model that is
/// not named stays as it was (on its simulator task). Returns the tables moved.
///
/// # Errors
/// A table without a model in this genesis or without an installed file, a repeated table, or a value out of its bound.
pub fn use_real_data_with(training: &mut TrainingGenesis, choices: &[RealChoice]) -> Result<Vec<u32>, String> {
    let mut moved = Vec::new();
    for c in choices {
        if moved.contains(&c.table_id) {
            return Err(format!("table {} is named twice", c.table_id));
        }
        if c.hidden > MODEL_MAX_HIDDEN || !(1..=TRAIN_K_MAX).contains(&c.k) || c.lr_q16 <= 0 {
            return Err(format!("table {}: hidden, k or lr_q16 out of bounds", c.table_id));
        }
        let ds = swanomaly_mined_train::real::installed(c.table_id)
            .ok_or_else(|| format!("table {}: no real-data file installed", c.table_id))?;
        // A table with no simulator task (SPA-06, ADR 0155) has no model until it is put on its file: the profile that names it creates it.
        if !training.models.iter().any(|m| m.table_id == c.table_id)
            && !AI_TABLES.iter().any(|(id, _)| *id == c.table_id)
        {
            training.models.push(ModelGenesis {
                table_id: c.table_id,
                task_version: TASK_VERSION_REAL,
                dim: 0,
                hidden: 0,
                params: ModelParams {
                    k: TRAIN_K_DEFAULT,
                    h: TRAIN_H_DEFAULT,
                    lr_q16: TRAIN_LR_Q16_DEFAULT,
                    clip: TRAIN_CLIP_DEFAULT,
                    baseline_q16: TRAIN_BASELINE_Q16_DEFAULT,
                },
                weights: Vec::new(),
                data_hash: None,
            });
        }
        let m = training
            .models
            .iter_mut()
            .find(|m| m.table_id == c.table_id)
            .ok_or_else(|| format!("table {}: no model in this genesis", c.table_id))?;
        m.task_version = TASK_VERSION_REAL;
        m.dim = u16::try_from(ds.dim()).map_err(|_| format!("table {}: too many features", c.table_id))?;
        m.hidden = c.hidden;
        m.params.k = c.k;
        m.params.lr_q16 = c.lr_q16;
        m.params.baseline_q16 = ds.train_rate_q16();
        m.weights = initial_model(m.table_id, ds.dim(), usize::from(c.hidden)).weights().to_vec();
        m.data_hash = Some(ds.hash());
        moved.push(c.table_id);
    }
    Ok(moved)
}

/// The hash of a model record's weights, the identifier of a model version (`Model::hash`): `None` when the record does not fit a model.
#[must_use]
pub fn model_hash(dim: u16, hidden: u16, weights: &[i32]) -> Option<[u8; 32]> {
    let shape = Shape { dim: usize::from(dim), hidden: usize::from(hidden) };
    Model::from_weights(shape, weights.to_vec()).map(|m| m.hash())
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_real_data_step_without_the_bound_file_is_refused() {
        // ADR 0149 part C: on the real-data task the node needs the file the genesis bound; no file is installed in these unit tests.
        let params = ModelParams { k: 2, h: 1, lr_q16: 32_768, clip: 262_144, baseline_q16: 6_554 };
        let (train, held) = ([[1u8; 32]], [[2u8; 32]]);
        let weights = vec![0; 6];
        let mut r = request(9_001, 5, &weights, &params, &train, &held);
        r.task_version = TASK_VERSION_REAL;
        for bound in [None, Some([7u8; 32])] {
            r.data_hash = bound;
            assert_eq!(ReferenceTrainer.train(&r).err(), Some(TrainError::WrongData));
        }
    }

    #[test]
    fn a_model_on_the_real_data_task_without_its_file_is_reported() {
        // no real-data file is installed in the unit tests of this crate
        assert_eq!(
            real_data_missing([(9_001, TASK_VERSION_REAL), (1_003, TASK_VERSION), (14_001, TASK_VERSION)]),
            vec![9_001]
        );
        assert_eq!(real_data_missing([(9_001, TASK_VERSION)]), Vec::<u32>::new());
        // without files nothing moves onto the real-data task
        let mut genesis = default_training(0, |_| true);
        let before = genesis.clone();
        assert_eq!(use_real_data(&mut genesis), Vec::<u32>::new());
        assert_eq!(genesis, before);
    }
    use swanomaly_primitives::hash::Hash;
    use swanomaly_state::train::{heldout_seed, train_seed};

    use super::*;

    fn request<'a>(
        table_id: u32,
        dim: u16,
        weights: &'a [i32],
        params: &'a ModelParams,
        train: &'a [Hash],
        held: &'a [Hash],
    ) -> TrainRequest<'a> {
        TrainRequest {
            table_id,
            task_version: TASK_VERSION,
            dim,
            hidden: 0,
            weights,
            params,
            train_seeds: train,
            heldout_seeds: held,
            data_hash: None,
        }
    }

    #[test]
    fn the_default_genesis_has_a_logistic_model_for_every_registered_ai_table() {
        let all = default_training(0, |_| true);
        assert_eq!(all.start_height, 0);
        assert_eq!(all.models.len(), AI_TABLES.len());
        for m in &all.models {
            assert_eq!((m.hidden, m.task_version, m.params.k, m.params.h), (0, 1, 32, 8));
            assert_eq!(m.weights.len(), usize::from(m.dim) + 1);
            assert!(m.weights.iter().all(|w| *w == 0), "a logistic model starts at zero");
        }
        let some = default_training(7, |id| id == 1003 || id == 1);
        assert_eq!(some.models.iter().map(|m| m.table_id).collect::<Vec<_>>(), vec![1003]);
        assert_eq!(some.start_height, 7);
    }

    /// One real step on every AI table: deterministic, the weights move, the held-out sums count the seeds, and the model before the
    /// step is the one scored (a model at zero predicts one half everywhere, so its score is the same number per run).
    #[test]
    fn the_reference_trainer_steps_every_ai_table_deterministically() {
        for m in default_training(0, |_| true).models {
            let parent = [3u8; 32];
            let train: Vec<Hash> = (0..4).map(|i| train_seed(&parent, 800, m.table_id, i)).collect();
            let held: Vec<Hash> = (0..3).map(|j| heldout_seed(&[5u8; 32], 800, m.table_id, j)).collect();
            let r = request(m.table_id, m.dim, &m.weights, &m.params, &train, &held);
            let a = ReferenceTrainer.train(&r).unwrap();
            let b = ReferenceTrainer.train(&r).unwrap();
            assert_eq!((a.weights.clone(), a.heldout), (b.weights, b.heldout), "table {}", m.table_id);
            assert_eq!(a.weights.len(), m.weights.len());
            assert!(a.heldout.n <= 3);
            if a.heldout.n > 0 {
                // p = 0.5 on a label 0 or 1: each run adds (0.5)^2 in Q32.
                assert_eq!(a.heldout.score_num, u128::from(a.heldout.n) * (1u128 << 30), "table {}", m.table_id);
            }
            // Empty seed lists leave the model unchanged and score nothing.
            let none = ReferenceTrainer.train(&request(m.table_id, m.dim, &m.weights, &m.params, &[], &[])).unwrap();
            assert_eq!((none.weights, none.heldout.n), (m.weights.clone(), 0));
        }
    }

    #[test]
    fn the_reference_trainer_refuses_what_it_cannot_train() {
        let p = ModelParams {
            k: 1,
            h: 0,
            lr_q16: TRAIN_LR_Q16_DEFAULT,
            clip: TRAIN_CLIP_DEFAULT,
            baseline_q16: TRAIN_BASELINE_Q16_DEFAULT,
        };
        let w = [0i32; 4];
        assert!(matches!(ReferenceTrainer.train(&request(1, 3, &w, &p, &[], &[])), Err(TrainError::NoTask)));
        let mut r = request(1003, 3, &w, &p, &[], &[]);
        r.task_version = 9;
        assert!(matches!(ReferenceTrainer.train(&r), Err(TrainError::NoTask)));
        // Weights that do not fit the shape.
        assert!(matches!(ReferenceTrainer.train(&request(1003, 3, &w[..3], &p, &[], &[])), Err(TrainError::Failed)));
    }

    #[test]
    fn a_model_hash_needs_a_shape_that_fits() {
        assert!(model_hash(3, 0, &[0, 0, 0, 0]).is_some());
        assert!(model_hash(3, 0, &[0, 0, 0]).is_none());
        assert_ne!(model_hash(3, 0, &[0, 0, 0, 0]), model_hash(3, 0, &[0, 0, 0, 1]));
    }
}

#[cfg(test)]
mod memo_tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Counts the steps it really computes.
    #[derive(Default)]
    struct Counting(AtomicU32);

    impl ModelTrainer for Counting {
        fn train(&self, request: &TrainRequest<'_>) -> Result<Trained, TrainError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Trained {
                weights: request.weights.iter().map(|w| w + 1).collect(),
                heldout: HeldoutSums { score_num: 7, baseline_num: 9, n: request.heldout_seeds.len() as u32 },
            })
        }
    }

    #[test]
    fn the_same_step_is_computed_once_and_another_step_is_computed_again() {
        let params = ModelParams { k: 4, h: 2, lr_q16: 1, clip: 2, baseline_q16: 3 };
        let weights = [1, 2, 3];
        let train = [[1u8; 32], [2u8; 32]];
        let held = [[3u8; 32]];
        let memo = MemoTrainer::new(Counting::default());
        let ask = |weights: &[i32], train: &[Hash]| {
            memo.train(&TrainRequest {
                table_id: 1_003,
                task_version: TASK_VERSION,
                dim: 3,
                hidden: 0,
                weights,
                params: &params,
                train_seeds: train,
                heldout_seeds: &held,
                data_hash: None,
            })
            .unwrap()
        };
        let first = ask(&weights, &train);
        let again = ask(&weights, &train);
        assert_eq!(first, again);
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), 1);
        // other weights, or other seeds, are another step
        ask(&[1, 2, 4], &train);
        ask(&weights, &train[..1]);
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), 3);
        // the oldest steps leave once more than MEMO_STEPS are kept
        for i in 0..=i32::try_from(MEMO_STEPS).unwrap() {
            ask(&[i + 10, 0, 0], &train);
        }
        let before = memo.inner.0.load(Ordering::SeqCst);
        ask(&weights, &train);
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), before + 1);
    }
}
