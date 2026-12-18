//! A training task and a training unit (ADR 0129): what a miner computes, run by run, to train the model while he mines.
//!
//! A [`TrainTask`] is one AI table's learning problem: from the seed of a run it gives the **features** of the state at a checkpoint
//! (integers, Q16) and the **label** (did the run end on the extreme?). A *unit* is `runs` such examples, drawn from seeds that are
//! bound to (table, model version, miner, unit number, index) by [`crate::run_seed`], so a miner cannot choose easy examples.
//!
//! The unit's work is the whole training step: simulate, take features and label, compute the integer gradient against the **public**
//! model version, and add it to the unit's contribution. The per-run leaf committed to the Merkle tree binds the trace of the run,
//! the example (features, label) and the digest of that run's gradient, so the two committee members, who hold the same public model,
//! recompute leaves bit for bit ([`TaskMember`]) and a miner who did not do the work is caught on a challenged run.
//!
//! This is not consensus and holds no private data: an AI table is treated as disclosed to its training miners (ADR 0117 §8).

use swanomaly_primitives::hash::{Hash, tagged_hash_parts};

use crate::intnet::Model;
use crate::{Member, UnitSpec, leaf_of, run_seed};

const RUN_TAG: &str = "swanomaly/v1/mined-train/run";
const CONTRIB_TAG: &str = "swanomaly/v1/mined-train/contribution";

/// One AI table's learning problem.
pub trait TrainTask {
    /// Table id of the AI table (the same as the one in [`UnitSpec`]).
    const TABLE_ID: u32;
    /// Number of features.
    const DIM: usize;
    /// The features (Q16, length [`Self::DIM`]) and the label of the run of `seed`, or `None` if the run fails.
    fn example(seed: &[u8; 32]) -> Option<(Vec<i32>, bool)>;
}

/// The hash of an integer vector (a gradient or an aggregated update).
#[must_use]
pub fn vector_hash(v: &[i64]) -> Hash {
    let mut bytes = Vec::with_capacity(v.len() * 8);
    for x in v {
        bytes.extend_from_slice(&x.to_le_bytes());
    }
    tagged_hash_parts(CONTRIB_TAG, &[&(v.len() as u64).to_le_bytes(), &bytes])
}

/// The digest of one run: example, label and the gradient it gives against `model`.
fn run_digest(features: &[i32], positive: bool, gradient: &[i64]) -> Hash {
    let mut f = Vec::with_capacity(features.len() * 4);
    for x in features {
        f.extend_from_slice(&x.to_le_bytes());
    }
    tagged_hash_parts(RUN_TAG, &[&f, &[u8::from(positive)], &vector_hash(gradient)])
}

/// The leaf of run `index`, recomputed from the seed against the public `model` (what a member does).
#[must_use]
pub fn recompute_task_leaf<T: TrainTask>(spec: &UnitSpec, model: &Model, index: u32) -> Option<Hash> {
    if model.shape().dim != T::DIM || spec.table_id != T::TABLE_ID {
        return None;
    }
    let (features, positive) = T::example(&run_seed(spec, index))?;
    let mut g = vec![0i64; model.shape().params()];
    model.add_gradient(&features, positive, &mut g);
    Some(leaf_of(spec, index, &run_digest(&features, positive, &g)))
}

/// A committee member that recomputes training leaves with the public model of the unit's version.
pub struct TaskMember<'a, T: TrainTask> {
    model: &'a Model,
    _task: core::marker::PhantomData<T>,
}

impl<'a, T: TrainTask> TaskMember<'a, T> {
    /// A member holding the public model `model`.
    #[must_use]
    pub fn new(model: &'a Model) -> Self {
        Self { model, _task: core::marker::PhantomData }
    }
}

impl<T: TrainTask> Member for TaskMember<'_, T> {
    fn recompute(&self, spec: &UnitSpec, index: u32) -> Option<Hash> {
        recompute_task_leaf::<T>(spec, self.model, index)
    }
}

/// What a miner produces for one unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitWork {
    /// One leaf per run, in order.
    pub leaves: Vec<Hash>,
    /// The mean gradient of the unit (integer, `shape.params()` entries): the sum over runs divided by the number of runs.
    pub contribution: Vec<i64>,
    /// Hash of the contribution (committed with the leaves).
    pub contribution_hash: Hash,
    /// Positive examples seen (for monitoring, not for payment).
    pub positives: u32,
}

/// The seeds of the runs of a unit, in order (what a card is given to simulate).
#[must_use]
pub fn unit_seeds(spec: &UnitSpec) -> Vec<[u8; 32]> {
    (0..spec.runs).map(|i| run_seed(spec, i)).collect()
}

/// Does the whole unit: every run, its leaf and the unit's mean gradient. `None` if the model does not fit the task or a run fails.
#[must_use]
pub fn run_unit<T: TrainTask>(spec: &UnitSpec, model: &Model) -> Option<UnitWork> {
    if model.shape().dim != T::DIM || spec.table_id != T::TABLE_ID || spec.runs == 0 {
        return None;
    }
    let examples: Option<Vec<(Vec<i32>, bool)>> = (0..spec.runs).map(|i| T::example(&run_seed(spec, i))).collect();
    unit_from_examples(spec, model, &examples?)
}

/// The unit built from examples simulated elsewhere (a GPU): `examples[i]` must be the example of the run of seed `run_seed(spec, i)`, in order.
/// The gradient, the leaves and the contribution are computed here, on the CPU, exactly as in [`run_unit`], so a member that recomputes the
/// challenged runs gets the same bits whatever produced the examples. `None` if the model does not fit, the count is wrong or an example is malformed.
#[must_use]
pub fn unit_from_examples(spec: &UnitSpec, model: &Model, examples: &[(Vec<i32>, bool)]) -> Option<UnitWork> {
    let dim = model.shape().dim;
    if spec.runs == 0 || examples.len() != spec.runs as usize || examples.iter().any(|(f, _)| f.len() != dim) {
        return None;
    }
    let n = model.shape().params();
    let mut sum = vec![0i64; n];
    let mut leaves = Vec::with_capacity(examples.len());
    let mut positives = 0u32;
    let mut g = vec![0i64; n];
    for (i, (features, positive)) in (0..spec.runs).zip(examples) {
        g.fill(0);
        model.add_gradient(features, *positive, &mut g);
        for (s, v) in sum.iter_mut().zip(&g) {
            *s = s.saturating_add(*v);
        }
        positives += u32::from(*positive);
        leaves.push(leaf_of(spec, i, &run_digest(features, *positive, &g)));
    }
    let runs = i64::from(spec.runs);
    let contribution: Vec<i64> = sum.iter().map(|s| s / runs).collect();
    let contribution_hash = vector_hash(&contribution);
    Some(UnitWork { leaves, contribution, contribution_hash, positives })
}
