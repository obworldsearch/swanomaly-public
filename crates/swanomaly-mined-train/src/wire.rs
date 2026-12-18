//! What miner, gateway and members must agree on byte for byte (ADR 0129): who a miner is, what he signs, and which AI tables exist.
//!
//! - **Miner id**: the hash of his submission public key. Commitments and openings are signed with that key (Ed25519, checked by the
//!   caller): without it anyone could commit bad units under a victim's name and get him struck and banned.
//! - **Signed messages** are hashes with their own tags, so a commit signature cannot be replayed as an opening or as a share.
//! - **Registry**: the AI tables known to the network and their learning task. Five today; a table is added here, in code,
//!   after its own decision, never by a message from a miner.

use swanomaly_primitives::hash::{Hash, tagged_hash_parts};

use crate::intnet::Model;
use crate::tables::{Atm03Task, Atm04Task, Fin01Task, Phy12Task, Swx01Task};
use crate::task::{TrainTask, UnitWork, recompute_task_leaf, run_unit};
use crate::{Opening, UnitSpec};

const MINER_TAG: &str = "swanomaly/v1/mined-train/miner";
const COMMIT_MSG_TAG: &str = "swanomaly/v1/mined-train/commit-message";
const OPEN_MSG_TAG: &str = "swanomaly/v1/mined-train/open-message";

/// The miner id of a submission public key.
#[must_use]
pub fn miner_id(submission_key: &[u8; 32]) -> Hash {
    tagged_hash_parts(MINER_TAG, &[submission_key])
}

/// The message a miner signs to commit to a unit (the height is the gateway's, not his).
#[must_use]
pub fn commit_message(spec: &UnitSpec, trace_root: &Hash, contribution_hash: &Hash) -> Hash {
    tagged_hash_parts(COMMIT_MSG_TAG, &[&spec.id(), &spec.unit_no.to_le_bytes(), trace_root, contribution_hash])
}

/// The message a miner signs to open the challenged runs of a commitment.
#[must_use]
pub fn open_message(commitment_hash: &Hash, openings: &[Opening]) -> Hash {
    let mut bytes = Vec::new();
    for o in openings {
        bytes.extend_from_slice(&o.index.to_le_bytes());
        bytes.extend_from_slice(&o.leaf);
        bytes.extend_from_slice(&o.proof.leaf_count.to_le_bytes());
        for s in &o.proof.siblings {
            bytes.extend_from_slice(s);
        }
    }
    tagged_hash_parts(OPEN_MSG_TAG, &[commitment_hash, &bytes])
}

/// The AI tables with a simulator task: the level tasks of ADR 0130 (ATM-03, ATM-04, SWX-01, PHY-12 v2, FIN-01).
pub const AI_TABLES: [u32; 5] = [1_003, 1_004, 9_001, 23_012, 15_001];

/// Calls `$body` with `$t` bound to the task type of `$id`, or evaluates `$none` if `$id` is not an AI table.
macro_rules! with_task {
    ($id:expr, |$t:ident| $body:expr, $none:expr) => {
        match $id {
            Atm03Task::TABLE_ID => {
                type $t = Atm03Task;
                $body
            }
            Atm04Task::TABLE_ID => {
                type $t = Atm04Task;
                $body
            }
            Swx01Task::TABLE_ID => {
                type $t = Swx01Task;
                $body
            }
            Phy12Task::TABLE_ID => {
                type $t = Phy12Task;
                $body
            }
            Fin01Task::TABLE_ID => {
                type $t = Fin01Task;
                $body
            }
            _ => $none,
        }
    };
}

/// Number of features of an AI table's task, or `None` if the table is not one.
#[must_use]
pub fn task_dim(table_id: u32) -> Option<usize> {
    with_task!(table_id, |T| Some(T::DIM), None)
}

/// Runs in one training unit of an AI table, or `None` if the table is not one.
#[must_use]
pub fn unit_runs(table_id: u32) -> Option<u32> {
    crate::tables::level_of(table_id).map(|_| crate::tables::unit_runs(table_id))
}

/// The features and label of the run of `seed` for an AI table (the private validation set is built from this).
#[must_use]
pub fn example_for(table_id: u32, seed: &[u8; 32]) -> Option<(Vec<i32>, bool)> {
    with_task!(table_id, |T| T::example(seed), None)
}

/// A miner's whole unit for `spec.table_id` against `model`.
#[must_use]
pub fn work_for(spec: &UnitSpec, model: &Model) -> Option<UnitWork> {
    with_task!(spec.table_id, |T| run_unit::<T>(spec, model), None)
}

/// The seeds of the runs of a unit of an AI table, in order (what a GPU is given), or `None` if the table is not one.
#[must_use]
pub fn seeds_for(spec: &UnitSpec) -> Option<Vec<[u8; 32]>> {
    with_task!(spec.table_id, |_T| Some(crate::task::unit_seeds(spec)), None)
}

/// A miner's whole unit built from examples simulated elsewhere (a GPU), one per seed of [`seeds_for`], in order. The CPU does the gradient,
/// the leaves and the contribution, so the result is bit for bit what [`work_for`] gives if the examples are the right ones.
#[must_use]
pub fn work_from_examples(spec: &UnitSpec, model: &Model, examples: &[(Vec<i32>, bool)]) -> Option<UnitWork> {
    with_task!(spec.table_id, |_T| crate::task::unit_from_examples(spec, model, examples), None)
}

/// The leaf of run `index` of the unit, recomputed by a member against `model`.
#[must_use]
pub fn leaf_for(spec: &UnitSpec, model: &Model, index: u32) -> Option<Hash> {
    with_task!(spec.table_id, |T| recompute_task_leaf::<T>(spec, model, index), None)
}
