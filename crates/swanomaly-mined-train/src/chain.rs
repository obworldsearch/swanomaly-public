//! The training step of a block, as consensus runs it (ADR 0142).
//!
//! This module is what a node executes for every block of an AI table: simulate the training runs of the step, add up the integer
//! gradients, take the mean, clip it to a maximum norm and apply it with a fixed learning rate; then score the model as it stood before
//! the step on the held-out runs, against a constant baseline. Everything is integer arithmetic (`i32` weights, `i64` accumulators,
//! `u128` squared errors, exact integer square root): no floating point is used here, and none is reachable from here. The rest of this
//! crate (the certification layer of ADR 0117 and the float aggregation of `aggregate.rs`) is not part of the step and is never called by
//! a node.
//!
//! - **Update rule.** `mean = (sum of the gradients of the examples that completed) / count`, truncating toward zero;
//!   `update = clip_l2(mean, clip)`; `w -= (update * lr) >> 16`, each weight bounded to `i32`. A step with no completed example leaves the
//!   model unchanged. A run that fails does so on every node (the simulators are deterministic), so it is skipped everywhere.
//! - **Held-out score.** For each held-out run that completes, the Brier numerator is the exact squared error `(p - y)^2` in Q32 of the model
//!   before the step, and of the constant `baseline_q16`; both are summed in `u128`.
//! - **Tasks.** One per AI table (ADR 0130): the level tasks of ATM-03, ATM-04, SWX-01, PHY-12 (simulator v2) and FIN-01.
//!   [`TASK_VERSION`] names this set of five tasks.

#![deny(clippy::float_arithmetic)]

use swanomaly_primitives::hash::{Hash, tagged_hash};

use crate::intagg::clip_l2;
use crate::intnet::{Model, ONE, Shape};
use crate::tables::{Atm03Task, Atm04Task, Fin01Task, LEVEL_DIM, Phy12Task, Swx01Task};
use crate::task::TrainTask;

/// Version of the set of training tasks of the AI tables with a simulator task as of ADR 0142: each table learns from runs of its simulator.
pub const TASK_VERSION: u32 = 1;
/// Version of the set of real-data tasks (ADR 0146): a table that has one learns from records of public measurements.
pub const TASK_VERSION_REAL: u32 = 2;

/// Table ids of the AI tables and the number of features of each task, in table id order.
pub const AI_TABLES: [(u32, usize); 5] = [
    (Atm03Task::TABLE_ID, LEVEL_DIM),
    (Atm04Task::TABLE_ID, LEVEL_DIM),
    (Swx01Task::TABLE_ID, LEVEL_DIM),
    (Fin01Task::TABLE_ID, LEVEL_DIM),
    (Phy12Task::TABLE_ID, LEVEL_DIM),
];

/// Held-out sums of one step (see the module documentation).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Heldout {
    /// Sum of squared errors of the model (Q32).
    pub score_num: u128,
    /// Sum of squared errors of the constant baseline (Q32).
    pub baseline_num: u128,
    /// Held-out runs that completed.
    pub n: u32,
}

/// The number of features of the task of `table_id` at `task_version`, if there is one.
#[must_use]
pub fn task_dim(table_id: u32, task_version: u32) -> Option<usize> {
    if task_version == TASK_VERSION_REAL {
        return crate::real::real_dim(table_id);
    }
    if task_version != TASK_VERSION {
        return None;
    }
    AI_TABLES.iter().find(|(id, _)| *id == table_id).map(|(_, dim)| *dim)
}

/// The initial model of an AI table: a logistic model of the task's features (the layout ADR 0130 measured best), `Model::init` on a fixed
/// per-table seed (all zero for a logistic model; the seed matters for a hidden layer).
#[must_use]
pub fn initial_model(table_id: u32, dim: usize, hidden: usize) -> Model {
    Model::init(Shape { dim, hidden }, &init_seed(table_id))
}

/// The fixed seed hash of the initial weights of a table.
#[must_use]
pub fn init_seed(table_id: u32) -> Hash {
    tagged_hash("swanomaly/v1/train-init", &table_id.to_le_bytes())
}

/// Where the example of a seed comes from: a simulator task, or a record of a real-data file.
pub type ExampleFn<'a> = &'a dyn Fn(&Hash) -> Option<(Vec<i32>, bool)>;

/// Sum of the gradients of the examples of `seeds` against `model`, and how many completed.
fn gradient_sum(model: &Model, seeds: &[Hash], example: ExampleFn<'_>) -> (Vec<i64>, u32) {
    let mut sum = vec![0i64; model.shape().params()];
    let mut done = 0u32;
    for seed in seeds {
        if let Some((features, positive)) = example(seed) {
            model.add_gradient(&features, positive, &mut sum);
            done += 1;
        }
    }
    (sum, done)
}

/// The mean of a gradient sum over `count` examples, truncating toward zero.
fn mean(sum: &[i64], count: u32) -> Vec<i64> {
    let n = i64::from(count.max(1));
    sum.iter().map(|s| s / n).collect()
}

/// One training step of task `T`: the model after the gradient of `seeds`, clipped and applied with the learning rate `lr` (Q16).
/// Returns the model and how many examples completed.
#[must_use]
pub fn train_step<T: TrainTask>(model: &Model, seeds: &[Hash], lr: i64, clip: i64) -> (Model, u32) {
    train_step_with(model, seeds, lr, clip, &T::example)
}

/// [`train_step`] with the examples given by `example` (the real-data tasks of ADR 0146 draw them from a file).
#[must_use]
pub fn train_step_with(model: &Model, seeds: &[Hash], lr: i64, clip: i64, example: ExampleFn<'_>) -> (Model, u32) {
    let (sum, done) = gradient_sum(model, seeds, example);
    let mut next = model.clone();
    if done > 0 {
        next.apply_update(&clip_l2(&mean(&sum, done), clip), lr);
    }
    (next, done)
}

/// The held-out sums of `model` on the examples of `seeds` against the constant baseline `baseline_q16`.
#[must_use]
pub fn heldout_sums<T: TrainTask>(model: &Model, seeds: &[Hash], baseline_q16: i64) -> Heldout {
    heldout_sums_with(model, seeds, baseline_q16, &T::example)
}

/// [`heldout_sums`] with the examples given by `example`.
#[must_use]
pub fn heldout_sums_with(model: &Model, seeds: &[Hash], baseline_q16: i64, example: ExampleFn<'_>) -> Heldout {
    let mut out = Heldout::default();
    for seed in seeds {
        let Some((features, positive)) = example(seed) else { continue };
        let target = if positive { ONE } else { 0 };
        let square = |p: i64| {
            let e = u128::from((p - target).unsigned_abs());
            e * e
        };
        out.score_num += square(model.predict(&features));
        out.baseline_num += square(baseline_q16);
        out.n += 1;
    }
    out
}

/// What one step of an AI table is given.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// The model before the step.
    pub model: &'a Model,
    /// Training seeds.
    pub train: &'a [Hash],
    /// Held-out seeds.
    pub heldout: &'a [Hash],
    /// Learning rate, Q16.
    pub lr: i64,
    /// Largest norm of the mean gradient.
    pub clip: i64,
    /// The constant the held-out score is compared with, Q16.
    pub baseline_q16: i64,
}

fn step_task<T: TrainTask>(s: &Step<'_>) -> Option<(Model, Heldout)> {
    if s.model.shape().dim != T::DIM {
        return None;
    }
    let scored = heldout_sums::<T>(s.model, s.heldout, s.baseline_q16);
    let (next, _) = train_step::<T>(s.model, s.train, s.lr, s.clip);
    Some((next, scored))
}

/// The whole step of the AI table `table_id`: the model after training on `train` and the held-out sums of the model before the step on
/// `heldout`. `None` when the table has no task at `task_version` or the model does not fit the task.
#[must_use]
pub fn step_for_table(table_id: u32, task_version: u32, step: &Step<'_>) -> Option<(Model, Heldout)> {
    if task_version == TASK_VERSION_REAL {
        return crate::real::step_for_real_table(table_id, step);
    }
    if task_version != TASK_VERSION {
        return None;
    }
    macro_rules! go {
        ($task:ty) => {
            step_task::<$task>(step)
        };
    }
    match table_id {
        Atm03Task::TABLE_ID => go!(Atm03Task),
        Atm04Task::TABLE_ID => go!(Atm04Task),
        Swx01Task::TABLE_ID => go!(Swx01Task),
        Fin01Task::TABLE_ID => go!(Fin01Task),
        Phy12Task::TABLE_ID => go!(Phy12Task),
        _ => None,
    }
}

/// The example of the run of `seed` for the AI table `table_id` (features Q16, label), the same call a training run makes.
#[must_use]
pub fn example_for_table(table_id: u32, seed: &Hash) -> Option<(Vec<i32>, bool)> {
    match table_id {
        Atm03Task::TABLE_ID => Atm03Task::example(seed),
        Atm04Task::TABLE_ID => Atm04Task::example(seed),
        Swx01Task::TABLE_ID => Swx01Task::example(seed),
        Fin01Task::TABLE_ID => Fin01Task::example(seed),
        Phy12Task::TABLE_ID => Phy12Task::example(seed),
        _ => None,
    }
}
