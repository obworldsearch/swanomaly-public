//! The integer network of mined training (ADR 0117 stage 1, ADR 0129): a small model whose forward pass, gradient and update are
//! integer arithmetic only, so the same weights and the same example give the same bits on every CPU and GPU host.
//!
//! - Weights, activations and errors are Q16 (`FRAC` = 16 fractional bits); accumulators are `i64`; every shift is an arithmetic shift,
//!   every division truncates toward zero, every clamp is explicit. No floating point appears in this module, so the two committee
//!   members, a CPU miner and a GPU miner recompute identical gradients (no tolerance is ever needed).
//! - Shape: `hidden == 0` is a logistic model (the linear baseline); `hidden > 0` is one `ReLU` layer then a logit.
//! - Output: a probability in Q16 through a piecewise-linear sigmoid (17 knots at the integers -8..=8, hard-coded). That function is
//!   the definition of the model; it is not claimed to equal the true sigmoid.
//! - Loss: the Brier score (sum of squared errors, exact in `u128`), used by the private validation gate.
//!
//! What it is for: an early-warning model that reads the state of a run at a checkpoint and outputs the probability that the run ends
//! on an extreme (a Black-Swan precursor). What it does not do: certify anything (see the crate root) or decide anything about a
//! discovery (only the founder confirms one, hard rule 6).

use swanomaly_primitives::hash::{Hash, tagged_hash_parts};

/// Fractional bits of every quantity.
pub const FRAC: u32 = 16;
/// 1.0 in Q16.
pub const ONE: i64 = 1 << FRAC;
/// Inputs are clamped to ±`INPUT_LIMIT` (8.0).
pub const INPUT_LIMIT: i64 = 8 * ONE;
/// Hidden activations are clamped to `0..=ACT_LIMIT` (256.0), which keeps every product far below the `i64` range.
pub const ACT_LIMIT: i64 = 256 * ONE;
/// Logits are clamped to ±`LOGIT_LIMIT` (16.0).
pub const LOGIT_LIMIT: i64 = 16 * ONE;

const MODEL_TAG: &str = "swanomaly/v1/mined-train/model";
const INIT_TAG: &str = "swanomaly/v1/mined-train/init";

/// Sigmoid knots at x = -8, -7, ..., 8, in Q16 (round(65536 / (1 + e^-x))).
const KNOTS: [i64; 17] =
    [22, 60, 162, 439, 1179, 3108, 7812, 17625, 32768, 47911, 57724, 62428, 64357, 65097, 65374, 65476, 65514];

/// The piecewise-linear sigmoid of a Q16 logit, as a Q16 probability.
#[must_use]
pub fn sigmoid_q16(x: i64) -> i64 {
    let x = x.clamp(-8 * ONE, 8 * ONE - 1);
    let shifted = x + 8 * ONE; // 0 .. 16*ONE - 1
    let k = usize::try_from(shifted >> FRAC).unwrap_or(0);
    let frac = shifted & (ONE - 1);
    let (a, b) = (KNOTS[k], KNOTS[k + 1]);
    a + (((b - a) * frac) >> FRAC)
}

/// The layout of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// Number of input features.
    pub dim: usize,
    /// Hidden units; 0 means a logistic (linear) model.
    pub hidden: usize,
}

impl Shape {
    /// Number of parameters.
    #[must_use]
    pub fn params(&self) -> usize {
        if self.hidden == 0 { self.dim + 1 } else { self.hidden * self.dim + self.hidden + self.hidden + 1 }
    }
}

/// A model: its shape and Q16 weights (`i32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    shape: Shape,
    w: Vec<i32>,
}

fn clamp_i32(v: i64) -> i32 {
    i32::try_from(v.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
}

impl Model {
    /// The largest shape any model may have (keeps every accumulator far below the `i64` range).
    pub const MAX_DIM: usize = 64;
    /// The largest hidden layer.
    pub const MAX_HIDDEN: usize = 32;

    /// A model from received weights; `None` if the shape is out of bounds or the number of weights does not fit it.
    #[must_use]
    pub fn from_weights(shape: Shape, w: Vec<i32>) -> Option<Model> {
        (shape.dim >= 1 && shape.dim <= Self::MAX_DIM && shape.hidden <= Self::MAX_HIDDEN && w.len() == shape.params())
            .then_some(Model { shape, w })
    }

    /// A model with all weights zero (the linear baseline starts here; its output is 0.5 everywhere).
    #[must_use]
    pub fn zeros(shape: Shape) -> Model {
        Model { shape, w: vec![0; shape.params()] }
    }

    /// A model whose weights come from `seed` (small, ±0.125), deterministic. A logistic model starts at zero.
    #[must_use]
    pub fn init(shape: Shape, seed: &Hash) -> Model {
        if shape.hidden == 0 {
            return Model::zeros(shape);
        }
        let mut w = Vec::with_capacity(shape.params());
        let mut counter = 0u64;
        while w.len() < shape.params() {
            let block = tagged_hash_parts(INIT_TAG, &[seed, &counter.to_le_bytes()]);
            counter += 1;
            for pair in block.as_chunks::<2>().0 {
                if w.len() == shape.params() {
                    break;
                }
                let v = i64::from(u16::from_le_bytes(*pair)) - 32_768; // -32768 .. 32767 = ±0.5
                w.push(clamp_i32(v / 4)); // ±0.125
            }
        }
        Model { shape, w }
    }

    /// The shape.
    #[must_use]
    pub fn shape(&self) -> Shape {
        self.shape
    }

    /// The weights.
    #[must_use]
    pub fn weights(&self) -> &[i32] {
        &self.w
    }

    /// The hash of the model (shape and every weight): the version identifier anchored by the model service.
    #[must_use]
    pub fn hash(&self) -> Hash {
        let mut bytes = Vec::with_capacity(self.w.len() * 4);
        for v in &self.w {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        tagged_hash_parts(
            MODEL_TAG,
            &[&(self.shape.dim as u64).to_le_bytes(), &(self.shape.hidden as u64).to_le_bytes(), &bytes],
        )
    }

    fn clamp_input(x: &[i32]) -> Vec<i64> {
        x.iter().map(|&v| i64::from(v).clamp(-INPUT_LIMIT, INPUT_LIMIT)).collect()
    }

    /// Hidden pre-activations and activations, and the logit, of one input.
    fn forward(&self, x: &[i64]) -> (Vec<i64>, Vec<i64>, i64) {
        let Shape { dim, hidden } = self.shape;
        if hidden == 0 {
            let acc: i64 = x.iter().zip(&self.w[..dim]).map(|(&xi, &wi)| xi * i64::from(wi)).sum();
            let logit = ((acc >> FRAC) + i64::from(self.w[dim])).clamp(-LOGIT_LIMIT, LOGIT_LIMIT);
            return (Vec::new(), Vec::new(), logit);
        }
        let (w1, rest) = self.w.split_at(hidden * dim);
        let (b1, rest) = rest.split_at(hidden);
        let (w2, b2) = rest.split_at(hidden);
        let mut z = Vec::with_capacity(hidden);
        let mut a = Vec::with_capacity(hidden);
        for h in 0..hidden {
            let acc: i64 = x.iter().zip(&w1[h * dim..(h + 1) * dim]).map(|(&xi, &wi)| xi * i64::from(wi)).sum();
            let zh = (acc >> FRAC) + i64::from(b1[h]);
            z.push(zh);
            a.push(zh.clamp(0, ACT_LIMIT));
        }
        let acc: i64 = a.iter().zip(w2).map(|(&ai, &wi)| ai * i64::from(wi)).sum();
        let logit = ((acc >> FRAC) + i64::from(b2[0])).clamp(-LOGIT_LIMIT, LOGIT_LIMIT);
        (z, a, logit)
    }

    /// The probability (Q16, `0..=ONE`) that the example is positive.
    #[must_use]
    pub fn predict(&self, features: &[i32]) -> i64 {
        let x = Self::clamp_input(features);
        sigmoid_q16(self.forward(&x).2)
    }

    /// Adds the gradient of one example to `acc` (length `shape.params()`), error `p - y` as the logit gradient (cross-entropy form).
    /// Returns the squared error (Q32) of this example for the Brier loss.
    pub fn add_gradient(&self, features: &[i32], positive: bool, acc: &mut [i64]) -> u128 {
        let Shape { dim, hidden } = self.shape;
        let input = Self::clamp_input(features);
        let (pre, act, logit) = self.forward(&input);
        let prob = sigmoid_q16(logit);
        let err = prob - if positive { ONE } else { 0 };
        if hidden == 0 {
            for col in 0..dim {
                acc[col] = acc[col].saturating_add((err * input[col]) >> FRAC);
            }
            acc[dim] = acc[dim].saturating_add(err);
        } else {
            // Layout: w1 (hidden x dim), b1 (hidden), w2 (hidden), b2 (1).
            let b1_start = hidden * dim;
            let w2_start = b1_start + hidden;
            let b2_idx = w2_start + hidden;
            for unit in 0..hidden {
                let w2_unit = i64::from(self.w[w2_start + unit]);
                let d_act = if pre[unit] > 0 && pre[unit] < ACT_LIMIT { (err * w2_unit) >> FRAC } else { 0 };
                for col in 0..dim {
                    acc[unit * dim + col] = acc[unit * dim + col].saturating_add((d_act * input[col]) >> FRAC);
                }
                acc[b1_start + unit] = acc[b1_start + unit].saturating_add(d_act);
                acc[w2_start + unit] = acc[w2_start + unit].saturating_add((err * act[unit]) >> FRAC);
            }
            acc[b2_idx] = acc[b2_idx].saturating_add(err);
        }
        let e = u128::from(err.unsigned_abs());
        e * e
    }

    /// Applies `w -= (update * lr) >> FRAC` to every weight (`lr` in Q16, `update` the aggregated mean gradient).
    pub fn apply_update(&mut self, update: &[i64], lr: i64) {
        for (w, u) in self.w.iter_mut().zip(update) {
            let delta = (u.saturating_mul(lr)) >> FRAC;
            *w = clamp_i32(i64::from(*w) - delta);
        }
    }

    /// Sum of squared errors (Q32, exact) on a labelled set.
    #[must_use]
    pub fn brier(&self, set: &[(Vec<i32>, bool)]) -> u128 {
        set.iter()
            .map(|(x, y)| {
                let err = self.predict(x) - if *y { ONE } else { 0 };
                let e = u128::from(err.unsigned_abs());
                e * e
            })
            .sum()
    }
}
