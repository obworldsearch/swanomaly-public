//! The integer model service of mined training (ADR 0117 §7, ADR 0129): aggregates the miners' certified contributions into one bounded
//! update, applies it only if a private validation set does not get worse, rolls back otherwise, and keeps a hash chain of versions.
//!
//! Everything is integer, so a second implementation (or the two committee members) reaches the same model version from the same
//! contributions: **the model is a pure function of the contributions the chain accepted**, in order.
//!
//! - [`clip_l2`]: each contribution is scaled down to a maximum norm (exact integer square root), so no single miner moves the model
//!   by more than that bound.
//! - [`trimmed_mean`]: per coordinate, the largest and smallest values are dropped before averaging, so up to the trimmed share of
//!   contributors cannot control any coordinate.
//! - [`IntService::round`]: clip, trim, apply with the learning rate, score on the validation set (Brier, exact), accept if the loss
//!   did not rise by more than the tolerance, else roll back. Every version's hash is chained: `chain_i = H(chain_{i-1}, round,
//!   update hash, accepted, model hash)`.
//!
//! Said plainly, as in [`crate::aggregate`]: a coordinated share above the trimmed fraction controls the result; an attack inside
//! the spread of honest contributions biases the model slowly, and only the cumulative validation gate catches the damage. The
//! validation set must stay private and fresh. Private platform; not consensus.

use swanomaly_primitives::hash::{Hash, tagged_hash_parts};

use crate::intnet::Model;
use crate::task::vector_hash;

const CHAIN_TAG: &str = "swanomaly/v1/mined-train/chain";

/// The integer square root of `n` (largest `r` with `r * r <= n`).
#[must_use]
pub fn isqrt(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << (n.ilog2() + 1).div_ceil(2);
    loop {
        let y = x.midpoint(n / x);
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Scales `v` down so that its Euclidean norm is at most `max_norm` (unchanged if already smaller). Truncation toward zero.
#[must_use]
pub fn clip_l2(v: &[i64], max_norm: i64) -> Vec<i64> {
    let max = u128::from(max_norm.unsigned_abs());
    let sq: u128 = v.iter().map(|&x| u128::from(x.unsigned_abs()) * u128::from(x.unsigned_abs())).sum();
    if sq <= max * max {
        return v.to_vec();
    }
    let norm = isqrt(sq).max(1);
    v.iter()
        .map(|&x| {
            i64::try_from(i128::from(x) * i128::try_from(max).unwrap_or(0) / i128::try_from(norm).unwrap_or(1))
                .unwrap_or(0)
        })
        .collect()
}

/// Coordinate-wise trimmed mean: per coordinate drop `cut` values at each end (`cut = n * trim_num / trim_den`, never more than
/// `(n - 1) / 2`), then the integer mean (truncated toward zero) of the rest. Empty input gives an empty vector.
#[must_use]
pub fn trimmed_mean(updates: &[Vec<i64>], trim_num: usize, trim_den: usize) -> Vec<i64> {
    let Some(first) = updates.first() else {
        return Vec::new();
    };
    let n = updates.len();
    let cut = (n * trim_num / trim_den.max(1)).min((n - 1) / 2);
    (0..first.len())
        .map(|j| {
            let mut col: Vec<i64> = updates.iter().map(|u| u[j]).collect();
            col.sort_unstable();
            let kept = &col[cut..n - cut];
            let sum: i128 = kept.iter().map(|&x| i128::from(x)).sum();
            i64::try_from(sum / i128::try_from(kept.len()).unwrap_or(1)).unwrap_or(0)
        })
        .collect()
}

/// The defence settings, fixed in advance (never tuned on an attack seen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Defence {
    /// Maximum norm of one contribution (Q16 units of the gradient).
    pub clip: i64,
    /// Trim share numerator and denominator (for example 1 / 4: a quarter at each end).
    pub trim: (usize, usize),
    /// A round is rejected if the validation loss (Q32) rises by more than this.
    pub tolerance: u128,
}

/// What happened to a round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Round {
    /// The update was applied; validation loss before and after.
    Accepted {
        /// Loss before.
        before: u128,
        /// Loss after.
        after: u128,
    },
    /// The update made the validation worse than the tolerance allows; the model stays.
    RolledBack {
        /// Loss before.
        before: u128,
        /// Loss the update would have given.
        after: u128,
    },
}

/// The model service: a model, its versions, a private validation set and the hash chain.
pub struct IntService {
    model: Model,
    versions: Vec<Model>,
    chain: Vec<Hash>,
    validation: Vec<(Vec<i32>, bool)>,
    defence: Defence,
}

impl IntService {
    /// A service at version 0.
    #[must_use]
    pub fn new(initial: Model, validation: Vec<(Vec<i32>, bool)>, defence: Defence) -> Self {
        let genesis =
            tagged_hash_parts(CHAIN_TAG, &[&[0u8; 32], &0u64.to_le_bytes(), &[0u8; 32], &[1u8], &initial.hash()]);
        Self { versions: vec![initial.clone()], chain: vec![genesis], model: initial, validation, defence }
    }

    /// The current model.
    #[must_use]
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Versions kept (0 is the initial model); rejected rounds add none.
    #[must_use]
    pub fn versions(&self) -> usize {
        self.versions.len()
    }

    /// The head of the hash chain (anchored with a transfer memo).
    #[must_use]
    pub fn chain_head(&self) -> Hash {
        *self.chain.last().unwrap_or(&[0; 32])
    }

    /// Validation loss of the current model.
    #[must_use]
    pub fn loss(&self) -> u128 {
        self.model.brier(&self.validation)
    }

    /// Applies one round of certified contributions with learning rate `lr` (Q16).
    pub fn round(&mut self, contributions: &[Vec<i64>], lr: i64) -> Round {
        let before = self.model.brier(&self.validation);
        let clipped: Vec<Vec<i64>> = contributions.iter().map(|c| clip_l2(c, self.defence.clip)).collect();
        let agg = trimmed_mean(&clipped, self.defence.trim.0, self.defence.trim.1);
        let round_no = u64::try_from(self.chain.len()).unwrap_or(u64::MAX);
        let mut candidate = self.model.clone();
        if !agg.is_empty() {
            candidate.apply_update(&agg, lr);
        }
        let after = candidate.brier(&self.validation);
        let accepted = after <= before.saturating_add(self.defence.tolerance);
        let prev = self.chain_head();
        let model_hash = if accepted { candidate.hash() } else { self.model.hash() };
        let link = tagged_hash_parts(
            CHAIN_TAG,
            &[&prev, &round_no.to_le_bytes(), &vector_hash(&agg), &[u8::from(accepted)], &model_hash],
        );
        self.chain.push(link);
        if accepted {
            self.model = candidate;
            self.versions.push(self.model.clone());
            Round::Accepted { before, after }
        } else {
            Round::RolledBack { before, after }
        }
    }

    /// Rolls the model back to a kept version (never beyond version 0).
    pub fn rollback_to(&mut self, version: usize) {
        let v = version.min(self.versions.len() - 1);
        self.model = self.versions[v].clone();
        self.versions.truncate(v + 1);
    }
}
