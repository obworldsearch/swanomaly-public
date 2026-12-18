//! # swanomaly-mined-train
//!
//! The **certification layer of mined training** (ADR 0117, stage 3 of the AI plan), as an executable reference: what a miner commits to
//! when his share carries a training unit, what the two committee members check, and when a share is certified. It trains nothing
//! (the model service of ADR 0117 §7 does); it answers one question: *did this miner really compute the runs he says he computed?*
//!
//! - **Unit binding** ([`UnitSpec`], [`run_seed`]): the seed of run `i` of a unit is a hash of (table id, model version, miner address,
//!   unit number, `i`) under the tag `swanomaly/v1/mined-train`; each unit number is used once. The miner cannot choose easy seeds.
//! - **Commitment** ([`commit`]): a Merkle tree over the per-run trace digests, plus the hash of his training contribution.
//! - **Challenge** ([`challenge`]): `k` distinct runs drawn from a hash of the commitment and a **beacon** the miner could not know when he
//!   committed (a later block hash, [`beacon_is_late_enough`]); no modulo bias.
//! - **Joint check** ([`certify`]): both members (2 of 2, ADR 0113) recompute the challenged runs. **No tolerance:** a member that cannot
//!   answer, or two members that disagree, mean *not certified*, never *accepted by one*; a leaf both members reproduce differently from
//!   the miner's is a **rejection**.
//! - **Soundness numbers** ([`escape_probability`], [`min_challenges`], [`deters_rational_cheating`]): exact, from the hypergeometric law.
//!
//! What this layer can and cannot do, said plainly: it makes *not doing the work* unprofitable and detectable. A malicious miner who
//! corrupts a few runs of many escapes a spot check with high probability (`1 − k/n` for one bad run); that threat is answered by the model
//! service's clipping, trimming and rollback (ADR 0117 §7), not by this layer. Nothing here touches consensus, the lottery, the difficulty,
//! the reward split or the cap, and nothing here holds private data: an AI table is treated as disclosed to its training miners (§8).
//! Private platform and miners only; never a consensus dependency (hard rule 6).

#![allow(
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    reason = "soundness arithmetic on counts far below 2^53; never consensus or a deterministic table path"
)]

pub mod aggregate;
pub mod chain;
pub mod golden;
pub mod hub;
pub mod intagg;
pub mod intnet;
pub mod real;
#[cfg(test)]
mod real_tests;
pub mod sentinel;
pub mod tables;
pub mod task;
pub mod wire;

use swanomaly_primitives::hash::{Hash, tagged_hash_parts};
use swanomaly_primitives::merkle::{self, MerkleProof};
use swanomaly_tsf::{Outcome, Simulator};

/// Tag of the seeds of training runs (ADR 0117 §3).
pub const SEED_TAG: &str = "swanomaly/v1/mined-train";
const UNIT_TAG: &str = "swanomaly/v1/mined-train/unit";
const LEAF_TAG: &str = "swanomaly/v1/mined-train/leaf";
const COMMIT_TAG: &str = "swanomaly/v1/mined-train/commitment";
const CHALLENGE_TAG: &str = "swanomaly/v1/mined-train/challenge";

/// Why a share is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The openings are not the challenged runs (the miner picked his own), or their number is wrong.
    WrongChallenge,
    /// An opening does not belong to the committed tree.
    BadProof,
    /// Both members reproduced a leaf that differs from the miner's: he did not compute that run.
    WrongRun,
}

/// The verdict on a share's training part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Every challenged run was reproduced by both members, bit for bit.
    Certified,
    /// The miner's part is wrong: the share is refused.
    Rejected(Reason),
    /// A member could not answer, or the two members disagree with each other: the share is **not** certified (and not accepted
    /// by one member alone); it may be re-checked later.
    NotCertified(Uncertain),
}

/// Why the check could not conclude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Uncertain {
    /// A member was unreachable or failed to recompute a challenged run.
    MemberUnavailable,
    /// The two members returned different leaves for the same run.
    MembersDisagree,
}

/// What identifies a training unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitSpec {
    /// Table id of the AI table.
    pub table_id: u32,
    /// Version of the model the unit trains.
    pub model_version: u32,
    /// Hash of the miner's address.
    pub miner: Hash,
    /// Unit number (each used once per miner).
    pub unit_no: u64,
    /// Runs in the unit.
    pub runs: u32,
}

impl UnitSpec {
    /// The identifier of the unit.
    #[must_use]
    pub fn id(&self) -> Hash {
        tagged_hash_parts(
            UNIT_TAG,
            &[
                &self.table_id.to_le_bytes(),
                &self.model_version.to_le_bytes(),
                &self.miner,
                &self.unit_no.to_le_bytes(),
                &self.runs.to_le_bytes(),
            ],
        )
    }
}

/// The seed of run `index` of the unit: bound to table, model version, miner, unit number and index.
#[must_use]
pub fn run_seed(spec: &UnitSpec, index: u32) -> [u8; 32] {
    tagged_hash_parts(
        SEED_TAG,
        &[
            &spec.table_id.to_le_bytes(),
            &spec.model_version.to_le_bytes(),
            &spec.miner,
            &spec.unit_no.to_le_bytes(),
            &index.to_le_bytes(),
        ],
    )
}

/// The leaf of a run: its trace digest, bound to the unit and the index so that a leaf cannot be moved between units or positions.
#[must_use]
pub fn leaf_of(spec: &UnitSpec, index: u32, trace_digest: &Hash) -> Hash {
    tagged_hash_parts(LEAF_TAG, &[&spec.id(), &index.to_le_bytes(), trace_digest])
}

/// The leaf of run `index`, recomputed with the table simulator `S` (what a member does).
#[must_use]
pub fn recompute_leaf<S: Simulator<K>, const K: usize>(spec: &UnitSpec, index: u32) -> Option<Hash> {
    let mut out = Outcome::<K>::default();
    S::run(&run_seed(spec, index), &mut out).ok()?;
    Some(leaf_of(spec, index, &out.trace_digest()))
}

/// What the miner publishes before any challenge exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Commitment {
    /// The unit.
    pub spec: UnitSpec,
    /// Merkle root over the per-run leaves.
    pub trace_root: Hash,
    /// Hash of his training contribution (the gradient bytes, held by the model service).
    pub contribution: Hash,
    /// Height at which the commitment is recorded.
    pub height: u64,
}

impl Commitment {
    /// The hash that seeds the challenge.
    #[must_use]
    pub fn hash(&self) -> Hash {
        tagged_hash_parts(
            COMMIT_TAG,
            &[&self.spec.id(), &self.trace_root, &self.contribution, &self.height.to_le_bytes()],
        )
    }
}

/// Builds the commitment from the miner's leaves (one per run, in order).
#[must_use]
pub fn commit(spec: UnitSpec, leaves: &[Hash], contribution: Hash, height: u64) -> Commitment {
    // The tree is over the hashed leaves, as `merkle::prove` and `merkle::verify` expect.
    let hashed: Vec<Hash> = leaves.iter().map(|l| merkle::leaf_hash(l)).collect();
    Commitment { spec, trace_root: merkle::root_from_leaf_hashes(&hashed), contribution, height }
}

/// The beacon (a later block hash) is usable only if it comes at least `min_lag` blocks after the commitment: the miner then
/// cannot have known it, nor ground his commitment against it.
#[must_use]
pub fn beacon_is_late_enough(commit_height: u64, beacon_height: u64, min_lag: u64) -> bool {
    beacon_height >= commit_height.saturating_add(min_lag)
}

/// `k` distinct run indices in `0..runs`, ascending, from the commitment and the beacon; rejection sampling removes the modulo bias.
/// If `k >= runs` every run is challenged.
#[must_use]
pub fn challenge(commitment: &Hash, beacon: &Hash, runs: u32, k: u32) -> Vec<u32> {
    if k >= runs {
        return (0..runs).collect();
    }
    let n = u64::from(runs);
    let limit = u64::MAX - u64::MAX % n;
    let mut chosen: Vec<u32> = Vec::with_capacity(k as usize);
    let mut counter = 0u64;
    while chosen.len() < k as usize {
        let block = tagged_hash_parts(CHALLENGE_TAG, &[commitment, beacon, &counter.to_le_bytes()]);
        counter += 1;
        for word in block.as_chunks::<8>().0 {
            let w = u64::from_le_bytes(*word);
            if w >= limit {
                continue;
            }
            let i = u32::try_from(w % n).unwrap_or(0);
            if !chosen.contains(&i) {
                chosen.push(i);
                if chosen.len() == k as usize {
                    break;
                }
            }
        }
    }
    chosen.sort_unstable();
    chosen
}

/// A run the miner reveals: its index, its leaf and the Merkle proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    /// Run index.
    pub index: u32,
    /// Leaf of the run.
    pub leaf: Hash,
    /// Inclusion proof.
    pub proof: MerkleProof,
}

/// The miner opens the challenged runs.
#[must_use]
pub fn open(leaves: &[Hash], indices: &[u32]) -> Vec<Opening> {
    let hashed: Vec<Hash> = leaves.iter().map(|l| merkle::leaf_hash(l)).collect();
    indices
        .iter()
        .filter_map(|&i| {
            let leaf = *leaves.get(i as usize)?;
            Some(Opening { index: i, leaf, proof: merkle::prove(&hashed, i as usize).ok()? })
        })
        .collect()
}

/// One committee member: recomputes the leaf of a run, or `None` if it cannot.
pub trait Member {
    /// The leaf this member computes for run `index` of the unit.
    fn recompute(&self, spec: &UnitSpec, index: u32) -> Option<Hash>;
}

/// Certifies the training part of a share.
///
/// Order of the checks: the openings must be exactly the challenged runs; each must belong to the commitment; then **both** members
/// recompute every opening. A member that does not answer, or members that disagree, make the share *not certified*; if both agree and
/// differ from the miner, he is *rejected*.
#[must_use]
pub fn certify(
    commitment: &Commitment,
    openings: &[Opening],
    beacon: &Hash,
    k: u32,
    members: [&dyn Member; 2],
) -> Verdict {
    let expected = challenge(&commitment.hash(), beacon, commitment.spec.runs, k);
    let mut given: Vec<u32> = openings.iter().map(|o| o.index).collect();
    given.sort_unstable();
    if given != expected {
        return Verdict::Rejected(Reason::WrongChallenge);
    }
    for o in openings {
        if o.proof.index != o.index
            || o.proof.leaf_count != commitment.spec.runs
            || !merkle::verify(&commitment.trace_root, &merkle::leaf_hash(&o.leaf), &o.proof)
        {
            return Verdict::Rejected(Reason::BadProof);
        }
    }
    let mut wrong = false;
    for o in openings {
        let (Some(a), Some(b)) =
            (members[0].recompute(&commitment.spec, o.index), members[1].recompute(&commitment.spec, o.index))
        else {
            return Verdict::NotCertified(Uncertain::MemberUnavailable);
        };
        if a != b {
            return Verdict::NotCertified(Uncertain::MembersDisagree);
        }
        wrong |= a != o.leaf;
    }
    if wrong { Verdict::Rejected(Reason::WrongRun) } else { Verdict::Certified }
}

/// Probability that `k` distinct challenged runs all miss the `bad` corrupted runs among `runs` (the cheater escapes): the
/// hypergeometric law, exactly.
#[must_use]
pub fn escape_probability(runs: u32, bad: u32, k: u32) -> f64 {
    if bad == 0 {
        return 1.0;
    }
    if bad >= runs || k > runs {
        return 0.0;
    }
    let (n, b) = (f64::from(runs), f64::from(bad));
    (0..k.min(runs - bad + 1)).fold(1.0, |acc, i| {
        let i = f64::from(i);
        acc * ((n - b - i).max(0.0) / (n - i))
    })
}

/// The smallest number of challenged runs for which a cheater corrupting `bad` of `runs` escapes with probability at most `2^-bits`.
#[must_use]
pub fn min_challenges(runs: u32, bad: u32, bits: u32) -> u32 {
    let target = 0.5f64.powi(i32::try_from(bits).unwrap_or(i32::MAX));
    (1..=runs).find(|&k| escape_probability(runs, bad, k) <= target).unwrap_or(runs)
}

/// Rational deterrence: a miner who corrupts `bad` runs saves `bad/runs` of the cost `C` and is paid `R` only if he escapes. He gains
/// by cheating when `(1 − escape) · R < (bad/runs) · C`. True if that never happens for any `bad` in `1..=runs`, for `reward / cost`.
#[must_use]
pub fn deters_rational_cheating(runs: u32, k: u32, reward_over_cost: f64) -> bool {
    (1..=runs).all(|bad| {
        let saved = f64::from(bad) / f64::from(runs);
        (1.0 - escape_probability(runs, bad, k)) * reward_over_cost >= saved
    })
}

#[cfg(test)]
mod hub_tests;
#[cfg(test)]
mod int_tests;
#[cfg(test)]
mod poison_tests;
#[cfg(test)]
mod tables_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod train_tests;
