//! The Sentinel (ADR 0129): the use of the mined model by the operator. From the state of a run at the checkpoint it gives the
//! probability that the run ends on an extreme (a Black-Swan precursor), ranks attempts by it, and tells how far that probability can be
//! trusted (a reliability table).
//!
//! What it is and is not, said plainly:
//! - It **proposes**: a ranking of seeds worth a closer look by the operator. It never confirms a discovery, never
//!   touches a block, a payment or a public surface (hard rule 6; results are the founder's, rule 2).
//! - Its probabilities are only as good as the measurement says: [`reliability`] is there so nobody uses an uncalibrated number, and
//!   a measurement against the one-feature rule decides whether it beats the one-feature
//!   rule at all. Until it does, the Sentinel is a ranking aid with no claim attached.

use crate::intnet::{Model, ONE};
use crate::wire::example_for;

/// A seed with the model's probability (Q16) that its run ends on the extreme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scored {
    /// The seed of the run.
    pub seed: [u8; 32],
    /// Probability, Q16 (`0..=ONE`).
    pub probability: i64,
}

/// Scores `seeds` of an AI table at its checkpoint and returns them most likely first (ties keep the input order). Seeds whose run fails
/// are left out. The label (what really happened) is computed by the same run but is **not** returned: this is the early warning.
#[must_use]
pub fn rank_seeds(table_id: u32, model: &Model, seeds: &[[u8; 32]]) -> Vec<Scored> {
    let mut scored: Vec<Scored> = seeds
        .iter()
        .filter_map(|seed| {
            example_for(table_id, seed)
                .map(|(features, _)| Scored { seed: *seed, probability: model.predict(&features) })
        })
        .collect();
    scored.sort_by_key(|s| std::cmp::Reverse(s.probability));
    scored
}

/// One row of a reliability table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bin {
    /// Lower edge of the probability bin, Q16.
    pub from: i64,
    /// Examples in the bin.
    pub count: u64,
    /// Sum of the predicted probabilities in the bin, Q16.
    pub predicted_sum: i128,
    /// Positives in the bin.
    pub positives: u64,
}

/// The reliability table of `model` on a labelled set: `bins` equal bins of predicted probability, each with how many examples fell in it,
/// their mean prediction and the share that really were positive. A reliable model has the two close in every well-filled bin.
#[must_use]
pub fn reliability(model: &Model, set: &[(Vec<i32>, bool)], bins: usize) -> Vec<Bin> {
    let bins = bins.max(1);
    let width = (ONE / i64::try_from(bins).unwrap_or(1)).max(1);
    let mut table: Vec<Bin> = (0..bins)
        .map(|b| Bin { from: i64::try_from(b).unwrap_or(0) * width, count: 0, predicted_sum: 0, positives: 0 })
        .collect();
    for (features, positive) in set {
        let p = model.predict(features);
        let b = usize::try_from(p / width).unwrap_or(0).min(bins - 1);
        table[b].count += 1;
        table[b].predicted_sum += i128::from(p);
        table[b].positives += u64::from(*positive);
    }
    table
}
