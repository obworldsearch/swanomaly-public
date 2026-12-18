//! # swanomaly-tsf
//!
//! Table Specification Framework (§9): the interface every reference simulator implements, the
//! outcome of an attempt, checkpoints and the trace digest, the step budget, calibration curves,
//! and the engine interface the miner uses (B.8), which never exposes S or a threshold.
//!
//! Determinism (§9.4): `no_std`, fixed point only, randomness only from `swanomaly-prng`
//! substreams, fixed iteration counts, little-endian checkpoints.
//!
//! The §9.3 sketch writes `Outcome<Self::CHECKPOINTS>`, which stable Rust cannot express; the
//! checkpoint count is therefore a const parameter of the trait, `Simulator<K>` (ADR 0019).

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

use alloc::vec::Vec;

use borsh::{BorshDeserialize, BorshSerialize};
use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::hash::{Hash, tagged_hash_parts};
use swanomaly_primitives::params::{CAL_STEP, DESCRIPTOR_MAX, SHARE_RARITY_OFFSET};
use swanomaly_primitives::tags;
use zeroize::Zeroize;

/// Largest checkpoint, in bytes.
pub const CHECKPOINT_MAX_BYTES: usize = 256;

/// Errors of a simulator run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SimError {
    /// The step budget of the cost class is exhausted.
    #[error("step budget exceeded")]
    BudgetExceeded,
    /// A checkpoint is larger than [`CHECKPOINT_MAX_BYTES`].
    #[error("checkpoint too large")]
    CheckpointTooLarge,
    /// The engine does not serve this table, version or rarity.
    #[error("engine not configured for this request")]
    Unsupported,
    /// An exact re-verification inside the simulator failed (a found object does not pass its
    /// independent check): routed as a Model anomaly (§13.3). Carries no result data.
    #[error("internal re-verification failed")]
    ModelAnomaly,
}

/// A quantised state snapshot with its canonical little-endian bytes (§9.5).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    len: u16,
    bytes: [u8; CHECKPOINT_MAX_BYTES],
}

impl core::fmt::Debug for Checkpoint {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Checkpoint({} bytes)", self.len)
    }
}

impl Checkpoint {
    /// An empty checkpoint.
    pub const EMPTY: Checkpoint = Checkpoint { len: 0, bytes: [0; CHECKPOINT_MAX_BYTES] };

    /// A checkpoint holding `bytes`.
    pub fn from_slice(bytes: &[u8]) -> Result<Checkpoint, SimError> {
        let mut c = Checkpoint::EMPTY;
        c.bytes.get_mut(..bytes.len()).ok_or(SimError::CheckpointTooLarge)?.copy_from_slice(bytes);
        c.len = u16::try_from(bytes.len()).map_err(|_| SimError::CheckpointTooLarge)?;
        Ok(c)
    }

    /// Canonical bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.get(..usize::from(self.len)).unwrap_or(&[])
    }
}

/// The result of one attempt (§9.3). S and the descriptor are private: an outcome is wiped
/// after use and never leaves the engine except through a sealed envelope (§12.5).
pub struct Outcome<const K: usize> {
    /// Quantised state snapshots at the fixed checkpoint schedule.
    pub checkpoints: [Checkpoint; K],
    /// Extreme statistic S, Q32.32.
    pub extreme_s: Fx64,
    /// Descriptor, Q16.16; the first `DESCRIPTOR_LEN` entries are used.
    pub descriptor: [Fx32; DESCRIPTOR_MAX],
}

impl<const K: usize> Default for Outcome<K> {
    fn default() -> Self {
        Outcome { checkpoints: [Checkpoint::EMPTY; K], extreme_s: Fx64::ZERO, descriptor: [Fx32::ZERO; DESCRIPTOR_MAX] }
    }
}

impl<const K: usize> Outcome<K> {
    /// D = H("swanomaly/v1/trace", canonical bytes of every checkpoint) (§6.6 step 5, §9.5).
    #[must_use]
    pub fn trace_digest(&self) -> Hash {
        let parts: Vec<&[u8]> = self.checkpoints.iter().map(Checkpoint::as_bytes).collect();
        tagged_hash_parts(tags::TRACE, &parts)
    }

    /// Overwrites every value (§12.5).
    pub fn wipe(&mut self) {
        for c in &mut self.checkpoints {
            c.bytes.zeroize();
            c.len = 0;
        }
        self.extreme_s = Fx64::ZERO;
        self.descriptor = [Fx32::ZERO; DESCRIPTOR_MAX];
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    }
}

impl<const K: usize> Drop for Outcome<K> {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Receives the full state of a traced run (research mode of the private platform).
pub trait TraceSink {
    /// State after `step`.
    fn step(&mut self, step: u32, state: &[Fx64]);
}

/// A sink that discards everything (mining mode).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoTrace;

impl TraceSink for NoTrace {
    fn step(&mut self, _step: u32, _state: &[Fx64]) {}
}

/// Native step counter that bounds the cost of an attempt (§9.4).
#[derive(Debug, Clone, Copy)]
pub struct StepBudget {
    remaining: u64,
}

impl StepBudget {
    /// A budget of `steps`.
    #[must_use]
    pub const fn new(steps: u64) -> StepBudget {
        StepBudget { remaining: steps }
    }

    /// Spends one step.
    pub fn charge(&mut self) -> Result<(), SimError> {
        self.remaining = self.remaining.checked_sub(1).ok_or(SimError::BudgetExceeded)?;
        Ok(())
    }
}

/// Dynamics type of a table (master brief §3, ADR 0048): selects its Validation Lab robustness
/// rule. Recorded in the table's manifest and TDD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Dynamics {
    /// Sensitive to initial conditions: a 10⁻⁶ perturbation of the initial state decorrelates the
    /// event; robustness is tested from a checkpoint just before onset and/or by the event's
    /// recurrence across an ensemble.
    Chaotic,
    /// Driven by stochastic forcing: the variants perturb the forcing.
    NoiseDriven,
    /// Stable deterministic: the classic initial-state perturbation.
    Stable,
    /// Exact arithmetic property of drawn integers (ADR 0072 §3, FQ-57 M2): no state to perturb;
    /// the Validation Lab recomputes S with an independent implementation and requires an exact
    /// match ([`Simulator::recompute_exact`]). No perturbation test is run.
    Exact,
}

/// A reference simulator (§9.3) with K checkpoints per attempt.
pub trait Simulator<const K: usize> {
    /// `table_id` of B.1.
    const TABLE_ID: u32;
    /// Table version.
    const VERSION: u32;
    /// Descriptor dimensions used, at most 32.
    const DESCRIPTOR_LEN: usize;
    /// Dynamics type from the table's TDD (master brief §3).
    const DYNAMICS: Dynamics;

    /// Mining and verification: deterministic and bounded.
    fn run(seed: &[u8; 32], out: &mut Outcome<K>) -> Result<(), SimError>;

    /// Research mode: the same outcome as `run`, plus the full state of every step.
    fn run_traced(seed: &[u8; 32], out: &mut Outcome<K>, sink: &mut dyn TraceSink) -> Result<(), SimError>;

    /// Robustness variant `k` of the same seed (Validation Lab only, §13.3). What it perturbs
    /// follows [`Self::DYNAMICS`] and the TDD: the initial state (stable), the forcing
    /// (noise-driven) or the state at a checkpoint just before the event onset (chaotic).
    fn run_perturbed(seed: &[u8; 32], k: u16, out: &mut Outcome<K>) -> Result<(), SimError>;

    /// Ensemble member `m` (1-based) of the same scenario: the seed's parameters and forcing with
    /// an independently perturbed initial state, used by the chaotic ensemble-recurrence rule
    /// (Validation Lab only). Tables whose TDD does not define an ensemble return `Unsupported`.
    fn run_ensemble_member(_seed: &[u8; 32], _m: u16, _out: &mut Outcome<K>) -> Result<(), SimError> {
        Err(SimError::Unsupported)
    }

    /// `exact` tables only (ADR 0072 §3): S of `seed` recomputed by a second implementation of the
    /// defining map, written separately from [`Self::run`], on the same input (Validation Lab
    /// only). Other tables return `Unsupported`.
    fn recompute_exact(_seed: &[u8; 32]) -> Result<Fx64, SimError> {
        Err(SimError::Unsupported)
    }
}

/// A private calibration curve (§6.8, §9.7): the threshold `Cal_t(b)` for every rarity level b
/// from `cal_min` to `cal_max` in 1/16-bit steps, monotonic non-decreasing.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct CalibrationCurve {
    /// Lowest rarity covered, bit units (multiple of `CAL_STEP`).
    pub cal_min: i64,
    /// Highest rarity covered, bit units.
    pub cal_max: i64,
    /// Thresholds in Q32.32 raw units, one per step from `cal_min` to `cal_max`.
    pub thresholds: Vec<i64>,
}

impl CalibrationCurve {
    /// Checks shape and monotonicity.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let steps = (self.cal_max - self.cal_min) / CAL_STEP + 1;
        self.cal_min % CAL_STEP == 0
            && self.cal_max % CAL_STEP == 0
            && self.cal_min < self.cal_max
            && i64::try_from(self.thresholds.len()).is_ok_and(|n| n == steps)
            && self.thresholds.windows(2).all(|w| w.first() <= w.get(1))
    }

    /// The curve cut at `cal_max` (bit units, a multiple of `CAL_STEP`): no threshold above it is
    /// served. A cap outside the curve's range leaves it unchanged.
    #[must_use]
    pub fn capped(mut self, cal_max: i64) -> CalibrationCurve {
        if cal_max > self.cal_min
            && cal_max < self.cal_max
            && cal_max % CAL_STEP == 0
            && let Ok(steps) = usize::try_from((cal_max - self.cal_min) / CAL_STEP + 1)
        {
            self.thresholds.truncate(steps);
            self.cal_max = cal_max;
        }
        self
    }

    /// `Cal_t(b)`, if b is a calibrated level.
    #[must_use]
    pub fn threshold(&self, b: i64) -> Option<Fx64> {
        if b < self.cal_min || b > self.cal_max || b % CAL_STEP != 0 {
            return None;
        }
        let i = usize::try_from((b - self.cal_min) / CAL_STEP).ok()?;
        self.thresholds.get(i).map(|t| Fx64::from_raw(*t))
    }

    /// `calibration_commitment` of the registry entry: H("swanomaly/v1/calibration", borsh(curve))
    /// (ADR 0019).
    pub fn commitment(&self) -> Result<Hash, swanomaly_primitives::PrimitivesError> {
        swanomaly_primitives::hash::hash_borsh(CALIBRATION_TAG, self)
    }
}

/// Tag of calibration commitments (ADR 0019). Private platform and registry tooling only.
pub const CALIBRATION_TAG: &str = "swanomaly/v1/calibration";

/// Seed of calibration attempt `i` of a table version (§9.7):
/// `H("swanomaly/calibration/seed", table_id ‖ version ‖ i)`, distinct from golden and mined
/// seeds. Shared by the calibration campaign and the share archive's calibration ingestion
/// (ADR 0062), so an archived calibration run regenerates bit-exactly.
#[must_use]
pub fn calibration_seed(table_id: u32, version: u32, i: u64) -> Hash {
    tagged_hash_parts(
        "swanomaly/calibration/seed",
        &[&table_id.to_le_bytes(), &version.to_le_bytes(), &i.to_le_bytes()],
    )
}

/// What an engine returns per attempt (B.8): the trace digest and the two rarity verdicts,
/// never S or a threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EngineResult {
    /// D.
    pub trace_digest: Hash,
    /// S ≥ `Cal_t(b)`.
    pub meets_block_rarity: bool,
    /// S ≥ `Cal_t(b − 4 bits)`.
    pub meets_share_rarity: bool,
}

/// A mining engine for one table version (B.8).
pub trait Engine {
    /// `(table_id, version)` served.
    fn table(&self) -> (u32, u32);
    /// Runs one attempt per seed at rarity `rarity_bits`.
    fn run_batch(&mut self, seeds: &[[u8; 32]], rarity_bits: i64, out: &mut [EngineResult]) -> Result<(), SimError>;
}

/// The reference simulator wrapped as an engine, with its private calibration curve.
pub struct ReferenceEngine<S: Simulator<K>, const K: usize> {
    curve: CalibrationCurve,
    _sim: core::marker::PhantomData<S>,
}

impl<S: Simulator<K>, const K: usize> ReferenceEngine<S, K> {
    /// An engine with a calibration curve.
    #[must_use]
    pub fn new(curve: CalibrationCurve) -> Self {
        ReferenceEngine { curve, _sim: core::marker::PhantomData }
    }
}

impl<S: Simulator<K>, const K: usize> Engine for ReferenceEngine<S, K> {
    fn table(&self) -> (u32, u32) {
        (S::TABLE_ID, S::VERSION)
    }

    fn run_batch(&mut self, seeds: &[[u8; 32]], rarity_bits: i64, out: &mut [EngineResult]) -> Result<(), SimError> {
        let block = self.curve.threshold(rarity_bits).ok_or(SimError::Unsupported)?;
        let share = self.curve.threshold(rarity_bits - SHARE_RARITY_OFFSET);
        let mut outcome = Outcome::<K>::default();
        for (seed, result) in seeds.iter().zip(out.iter_mut()) {
            S::run(seed, &mut outcome)?;
            *result = EngineResult {
                trace_digest: outcome.trace_digest(),
                meets_block_rarity: outcome.extreme_s >= block,
                meets_share_rarity: share.is_some_and(|t| outcome.extreme_s >= t),
            };
            outcome.wipe();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoints_and_curves() {
        let c = Checkpoint::from_slice(&[1, 2, 3]).unwrap();
        assert_eq!(c.as_bytes(), &[1, 2, 3]);
        assert_eq!(Checkpoint::from_slice(&[0; 257]), Err(SimError::CheckpointTooLarge));
        let curve = CalibrationCurve {
            cal_min: 8 * 65_536,
            cal_max: 8 * 65_536 + 2 * CAL_STEP,
            thresholds: alloc::vec![1, 2, 2],
        };
        assert!(curve.is_valid());
        assert_eq!(curve.threshold(8 * 65_536 + CAL_STEP), Some(Fx64::from_raw(2)));
        assert_eq!(curve.threshold(8 * 65_536 + 1), None);
        assert_eq!(curve.threshold(7 * 65_536), None);
        let bad = CalibrationCurve { thresholds: alloc::vec![3, 2, 1], ..curve };
        assert!(!bad.is_valid());
        let mut budget = StepBudget::new(1);
        assert_eq!(budget.charge(), Ok(()));
        assert_eq!(budget.charge(), Err(SimError::BudgetExceeded));
    }
}
