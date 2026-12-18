//! The model service's defence against poisoned contributions (ADR 0117 §7): clip, trim, validate, roll back.
//!
//! A certified training unit proves the miner *computed* his gradient (the certification layer); it does not prove the gradient is *harmless*: a miner can run the real
//! computation on corrupted labels, or send a real-looking vector pointing the wrong way. This module is the second line: it bounds what any single contribution can do and
//! refuses an assembled update that makes a fresh validation worse.
//!
//! - [`clip_l2`]: every contribution is scaled down to a maximum norm, so no contributor can move the model by more than that bound alone.
//! - [`trimmed_mean`] (coordinate-wise): the largest and smallest values of each coordinate are discarded before averaging, so up to the trimmed share of contributors cannot control any coordinate.
//! - [`ModelService`]: applies an aggregated update only if the loss on a **validation set of fresh runs** (never given to miners) does not get worse by more than a tolerance; otherwise the round is
//!   rejected and the model stays at its previous version (rollback), and every version is kept.
//!
//! What it cannot do, said plainly: a coordinated share above the trimmed fraction controls the result; an attack that stays within the spread of honest contributions biases the model slowly
//! (the validation gate catches the cumulative damage, not a single round); the validation set must stay private and fresh (the service's secret, hard rule 2). Private platform; floats are fine here.

#![allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "private-platform statistics on small vectors (a trim share of at most 0.49 times a count); never consensus"
)]

/// Scales `v` down so that its Euclidean norm is at most `max_norm` (unchanged if already smaller; non-finite vectors become zero).
#[must_use]
pub fn clip_l2(v: &[f64], max_norm: f64) -> Vec<f64> {
    if v.iter().any(|x| !x.is_finite()) {
        return vec![0.0; v.len()];
    }
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if norm <= max_norm || norm == 0.0 {
        return v.to_vec();
    }
    let s = max_norm / norm;
    v.iter().map(|x| x * s).collect()
}

/// Coordinate-wise trimmed mean: for each coordinate drop the `trim` share of the smallest and of the largest values, average the rest.
/// With `trim = 0` this is the plain mean; with `trim` near 0.5 it approaches the median. Empty input gives an empty vector.
#[must_use]
pub fn trimmed_mean(updates: &[Vec<f64>], trim: f64) -> Vec<f64> {
    let Some(first) = updates.first() else {
        return Vec::new();
    };
    let n = updates.len();
    let cut = ((n as f64) * trim.clamp(0.0, 0.49)).floor() as usize;
    (0..first.len())
        .map(|j| {
            let mut col: Vec<f64> = updates.iter().map(|u| u[j]).collect();
            col.sort_by(f64::total_cmp);
            let kept = &col[cut..n - cut];
            kept.iter().sum::<f64>() / kept.len() as f64
        })
        .collect()
}

/// The defence settings (fixed in advance, never tuned on an attack seen).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Defence {
    /// Maximum norm of one contribution.
    pub clip: f64,
    /// Share trimmed at each end per coordinate.
    pub trim: f64,
    /// A round is rejected if the validation loss rises by more than this.
    pub tolerance: f64,
}

/// Aggregates the contributions of a round: clip each, then trimmed mean.
#[must_use]
pub fn aggregate(updates: &[Vec<f64>], d: &Defence) -> Vec<f64> {
    let clipped: Vec<Vec<f64>> = updates.iter().map(|u| clip_l2(u, d.clip)).collect();
    trimmed_mean(&clipped, d.trim)
}

/// What happened to a round.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Round {
    /// The update was applied; the validation loss before and after.
    Accepted {
        /// Loss before.
        before: f64,
        /// Loss after.
        after: f64,
    },
    /// The update made the validation worse than the tolerance allows; the model stays at its previous version.
    RolledBack {
        /// Loss before.
        before: f64,
        /// Loss the update would have given.
        after: f64,
    },
}

/// The model service: a model, its versions and a private validation function.
pub struct ModelService<F: Fn(&[f64]) -> f64> {
    weights: Vec<f64>,
    versions: Vec<Vec<f64>>,
    validation_loss: F,
    defence: Defence,
}

impl<F: Fn(&[f64]) -> f64> ModelService<F> {
    /// A service at version 0.
    pub fn new(initial: Vec<f64>, validation_loss: F, defence: Defence) -> Self {
        Self { versions: vec![initial.clone()], weights: initial, validation_loss, defence }
    }

    /// The current weights.
    #[must_use]
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    /// Number of versions kept (0 is the initial model).
    #[must_use]
    pub fn versions(&self) -> usize {
        self.versions.len()
    }

    /// Applies one round of contributions with learning rate `lr`: aggregate, then accept or roll back on the validation loss.
    pub fn round(&mut self, updates: &[Vec<f64>], lr: f64) -> Round {
        let before = (self.validation_loss)(&self.weights);
        let agg = aggregate(updates, &self.defence);
        if agg.is_empty() {
            return Round::Accepted { before, after: before };
        }
        let candidate: Vec<f64> = self.weights.iter().zip(&agg).map(|(w, g)| w - lr * g).collect();
        let after = (self.validation_loss)(&candidate);
        if after.is_finite() && after <= before + self.defence.tolerance {
            self.weights = candidate;
            self.versions.push(self.weights.clone());
            Round::Accepted { before, after }
        } else {
            Round::RolledBack { before, after }
        }
    }

    /// Rolls the model back to a kept version (never beyond version 0).
    pub fn rollback_to(&mut self, version: usize) {
        let v = version.min(self.versions.len() - 1);
        self.weights = self.versions[v].clone();
        self.versions.truncate(v + 1);
    }
}
