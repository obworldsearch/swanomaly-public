//! Golden vectors of the training step (ADR 0142): what the examples, the gradients and the models of consecutive steps are, bit for bit,
//! on every platform. The vectors are recomputed from fixed seeds by the code a node runs; `golden/train-v1.json` holds the values
//! computed on the Linux build, and the test of this crate (and the same test cross-built for Windows) compares them.
//!
//! For each AI table, [`EXAMPLES`] training seeds give an example (features Q16, label) and, against the initial model of each of the two
//! layouts, the hash of that example's gradient. Then [`STEPS`] consecutive steps are taken, step `s` on the training seeds
//! `32 s .. 32 s + 32` and the held-out seeds `8 s .. 8 s + 8`, with the default parameters: each step records the hash of the new weights and
//! the held-out sums.
//!
//! Integer only. Not part of the consensus path.

#![deny(clippy::float_arithmetic)]

use swanomaly_primitives::hash::{Hash, tagged_hash};

use crate::chain::{AI_TABLES, Heldout, Step, TASK_VERSION, example_for_table, initial_model, step_for_table};
use crate::intnet::Model;
use crate::task::vector_hash;

/// Training examples per table in the file.
pub const EXAMPLES: usize = 256;
/// Consecutive steps per table and layout in the file.
pub const STEPS: usize = 8;
/// Training seeds per step.
pub const K: usize = 32;
/// Held-out seeds per step.
pub const H: usize = 8;
/// Learning rate of the vectors, Q16.
pub const LR: i64 = swanomaly_primitives::params::TRAIN_LR_Q16_DEFAULT;
/// Clip of the vectors.
pub const CLIP: i64 = swanomaly_primitives::params::TRAIN_CLIP_DEFAULT;
/// Baseline of the vectors, Q16.
pub const BASELINE: i64 = swanomaly_primitives::params::TRAIN_BASELINE_Q16_DEFAULT;
/// Hidden units of the second layout.
pub const NETWORK_HIDDEN: usize = 8;

/// Training seed `i` of the vectors of `table_id`.
#[must_use]
pub fn train_seed(table_id: u32, i: u32) -> Hash {
    tagged_hash("swanomaly/v1/golden-train", &[table_id.to_le_bytes(), i.to_le_bytes()].concat())
}

/// Held-out seed `j` of the vectors of `table_id`.
#[must_use]
pub fn heldout_seed(table_id: u32, j: u32) -> Hash {
    tagged_hash("swanomaly/v1/golden-heldout", &[table_id.to_le_bytes(), j.to_le_bytes()].concat())
}

/// One example and the hashes of its gradient against the initial model of each layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExampleVector {
    /// Features, Q16.
    pub features: Vec<i32>,
    /// Label.
    pub positive: bool,
    /// Hash of the gradient against the initial logistic model.
    pub gradient_linear: Hash,
    /// Hash of the gradient against the initial network model.
    pub gradient_network: Hash,
}

/// One step: the hash of the new weights and the held-out sums.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepVector {
    /// `Model::hash` of the weights after the step.
    pub weights_hash: Hash,
    /// Held-out sums of the model before the step.
    pub heldout: Heldout,
}

/// The consecutive steps of one layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutVector {
    /// Hidden units (0: logistic).
    pub hidden: usize,
    /// Hash of the initial model.
    pub initial_hash: Hash,
    /// The steps in order.
    pub steps: Vec<StepVector>,
    /// The weights after the last step.
    pub final_weights: Vec<i32>,
}

/// Everything recorded for one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableVector {
    /// Table id.
    pub table_id: u32,
    /// Number of features.
    pub dim: usize,
    /// The examples.
    pub examples: Vec<ExampleVector>,
    /// The held-out examples the steps scored (`None`: the run failed and was skipped), `H` per step.
    pub heldout: Vec<Option<(Vec<i32>, bool)>>,
    /// The two layouts.
    pub layouts: Vec<LayoutVector>,
}

fn gradient_hash(model: &Model, features: &[i32], positive: bool) -> Hash {
    let mut g = vec![0i64; model.shape().params()];
    model.add_gradient(features, positive, &mut g);
    vector_hash(&g)
}

/// The vectors of one table: `examples` examples and `steps` steps per layout (`examples >= 32 * steps` so that every step has its seeds).
/// `None` for a table that has no task.
#[must_use]
pub fn table_vector(table_id: u32, examples: usize, steps: usize) -> Option<TableVector> {
    let dim = AI_TABLES.iter().find(|(id, _)| *id == table_id).map(|(_, d)| *d)?;
    let linear = initial_model(table_id, dim, 0);
    let network = initial_model(table_id, dim, NETWORK_HIDDEN);
    let mut out = Vec::with_capacity(examples);
    for i in 0..examples {
        let (features, positive) = example_for_table(table_id, &train_seed(table_id, u32::try_from(i).ok()?))?;
        out.push(ExampleVector {
            gradient_linear: gradient_hash(&linear, &features, positive),
            gradient_network: gradient_hash(&network, &features, positive),
            features,
            positive,
        });
    }
    let heldout: Vec<Option<(Vec<i32>, bool)>> = (0..H * steps)
        .map(|j| example_for_table(table_id, &heldout_seed(table_id, u32::try_from(j).unwrap_or(0))))
        .collect();
    let mut layouts = Vec::new();
    for mut model in [linear, network] {
        let hidden = model.shape().hidden;
        let initial_hash = model.hash();
        let mut recorded = Vec::with_capacity(steps);
        for s in 0..steps {
            let train: Vec<Hash> =
                (K * s..K * (s + 1)).map(|i| train_seed(table_id, u32::try_from(i).unwrap_or(u32::MAX))).collect();
            let heldout: Vec<Hash> =
                (H * s..H * (s + 1)).map(|j| heldout_seed(table_id, u32::try_from(j).unwrap_or(u32::MAX))).collect();
            let step =
                Step { model: &model, train: &train, heldout: &heldout, lr: LR, clip: CLIP, baseline_q16: BASELINE };
            let (next, scored) = step_for_table(table_id, TASK_VERSION, &step)?;
            model = next;
            recorded.push(StepVector { weights_hash: model.hash(), heldout: scored });
        }
        layouts.push(LayoutVector { hidden, initial_hash, steps: recorded, final_weights: model.weights().to_vec() });
    }
    Some(TableVector { table_id, dim, examples: out, heldout, layouts })
}

fn hex(h: &Hash) -> String {
    use std::fmt::Write;
    h.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn ints(v: &[i32]) -> String {
    format!("[{}]", v.iter().map(ToString::to_string).collect::<Vec<_>>().join(","))
}

impl TableVector {
    /// The vectors as JSON text, the layout of `golden/train-v1.json` (numbers that can exceed 2^53 are decimal strings).
    #[must_use]
    pub fn to_json(&self) -> String {
        let examples: Vec<String> = self
            .examples
            .iter()
            .map(|e| {
                format!(
                    "{{\"f\":{},\"y\":{},\"gl\":\"{}\",\"gn\":\"{}\"}}",
                    ints(&e.features),
                    u8::from(e.positive),
                    hex(&e.gradient_linear),
                    hex(&e.gradient_network)
                )
            })
            .collect();
        let layouts: Vec<String> = self
            .layouts
            .iter()
            .map(|l| {
                let steps: Vec<String> = l
                    .steps
                    .iter()
                    .map(|s| {
                        format!(
                            "{{\"weights_hash\":\"{}\",\"score_num\":\"{}\",\"baseline_num\":\"{}\",\"n\":{}}}",
                            hex(&s.weights_hash),
                            s.heldout.score_num,
                            s.heldout.baseline_num,
                            s.heldout.n
                        )
                    })
                    .collect();
                format!(
                    "{{\"hidden\":{},\"initial_hash\":\"{}\",\"steps\":[{}],\"final_weights\":{}}}",
                    l.hidden,
                    hex(&l.initial_hash),
                    steps.join(","),
                    ints(&l.final_weights)
                )
            })
            .collect();
        let heldout: Vec<String> = self
            .heldout
            .iter()
            .map(|e| match e {
                Some((f, y)) => format!("{{\"f\":{},\"y\":{}}}", ints(f), u8::from(*y)),
                None => "null".to_string(),
            })
            .collect();
        format!(
            "{{\"table_id\":{},\"dim\":{},\"examples\":[{}],\"heldout\":[{}],\"layouts\":[{}]}}",
            self.table_id,
            self.dim,
            examples.join(","),
            heldout.join(","),
            layouts.join(",")
        )
    }
}
