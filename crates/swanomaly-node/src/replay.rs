//! The node's replay of an attempt (ADR 0139, an internal working paper section 3): the bit-exact reference simulator of the
//! drawn table, with the table's public calibration curve. The node runs it for the winning attempt of every block and for every
//! paid share; no signature of any third party stands in for it.

use swanomaly_primitives::hash::Hash;
use swanomaly_primitives::params::SHARE_RARITY_OFFSET;
use swanomaly_state::replay::{AttemptReplay, ReplayError, Replayed};
use swanomaly_tsf::{CalibrationCurve, Outcome, Simulator};

macro_rules! reference_tables {
    ($(($krate:ident, $sim:ident)),+ $(,)?) => {
        /// Runs the reference simulator of a table version of this build, if it has one and a calibration curve.
        fn run_reference(table_id: u32, version: u32, seed: &Hash, rarity_bits: i64) -> Option<Result<Replayed, ReplayError>> {
            $(
                {
                    use $krate::{CHECKPOINTS, calibration as c, $sim};
                    if (table_id, version) == (<$sim as Simulator<CHECKPOINTS>>::TABLE_ID, <$sim as Simulator<CHECKPOINTS>>::VERSION) {
                        if !c::CALIBRATED {
                            return None;
                        }
                        let curve = CalibrationCurve { cal_min: c::CURVE_MIN, cal_max: c::CURVE_MAX, thresholds: c::CURVE.to_vec() };
                        // A rarity outside the curve cannot be judged: the block is refused, and before the simulator runs, which costs tens of
                        // milliseconds that a forged block would make the node spend for nothing (review 2026-12-19, H1). The answer is the same.
                        // Open lottery (`rarity_bits` = 0): any score above zero counts. Zero is a run rejected at its start, which costs next to
                        // nothing and must not be a free ticket.
                        let block = if rarity_bits == 0 { Some(swanomaly_fixmath::Fx64::from_raw(1)) } else { curve.threshold(rarity_bits) };
                        let Some(block) = block else {
                            return Some(Err(ReplayError::Engine));
                        };
                        let mut outcome = Outcome::<CHECKPOINTS>::default();
                        if <$sim as Simulator<CHECKPOINTS>>::run(seed, &mut outcome).is_err() {
                            return Some(Err(ReplayError::Engine));
                        }
                        let share = if rarity_bits == 0 { Some(swanomaly_fixmath::Fx64::from_raw(1)) } else { curve.threshold(rarity_bits - SHARE_RARITY_OFFSET) };
                        let replayed = Replayed {
                            trace_digest: outcome.trace_digest(),
                            wins_block: outcome.extreme_s >= block,
                            wins_share: share.is_some_and(|t| outcome.extreme_s >= t),
                        };
                        outcome.wipe();
                        return Some(Ok(replayed));
                    }
                }
            )+
            None
        }
    };
}

reference_tables!(
    (table_atm_11_v1, Atm11),
    (table_atm_03_v1, Atm03),
    (table_atm_03_v2, Atm03),
    (table_atm_04_v1, Atm04),
    (table_swx_01_v1, Swx01),
    (table_swx_01_v2, Swx01),
    (table_spa_06_v1, Spa06),
    (table_swx_04_v1, Swx04),
    (table_fin_01_v1, Fin01),
    (table_fin_01_v2, Fin01),
    (table_phy_12_v1, Phy12),
    (table_phy_12_v2, Phy12),
);

/// Replay with the reference simulators of this build (the twelve of the testnet and SPA-06, a table of the mainnet launch set, ADR 0157).
#[derive(Debug, Clone, Copy, Default)]
pub struct ReferenceReplay;

impl AttemptReplay for ReferenceReplay {
    fn replay(
        &self,
        table_id: u32,
        table_version: u32,
        seed: &Hash,
        rarity_bits: i64,
    ) -> Result<Replayed, ReplayError> {
        run_reference(table_id, table_version, seed, rarity_bits).unwrap_or(Err(ReplayError::NoEngine))
    }
}

/// Attempts a [`MemoReplay`] remembers: a round pays a few hundred shares, and the next round's replays come on top.
const MEMO_ATTEMPTS: usize = 4096;
/// A replay slower than this is written to the log.
const SLOW_REPLAY: std::time::Duration = std::time::Duration::from_millis(300);

type MemoKey = (u32, u32, Hash, i64);

#[derive(Default)]
struct Memory {
    answers: std::collections::HashMap<MemoKey, Result<Replayed, ReplayError>>,
    order: std::collections::VecDeque<MemoKey>,
}

/// A replay that remembers what it computed. Replaying an attempt is a pure function of the table, its version, the seed and the rarity
/// bits, and the node asks for the same one many times: when a share arrives, then again in every template that pays it (one per miner
/// address, under the node lock), and again when a block that pays it comes back for validation. Each replay is a whole simulation,
/// tens of milliseconds, so a template that pays 50 shares held the lock for seconds. The answer is the one the inner replay gives,
/// so no block changes validity.
pub struct MemoReplay<T> {
    inner: T,
    memory: std::sync::Mutex<Memory>,
}

impl<T: AttemptReplay> MemoReplay<T> {
    /// Wraps `inner`.
    #[must_use]
    pub fn new(inner: T) -> MemoReplay<T> {
        MemoReplay { inner, memory: std::sync::Mutex::new(Memory::default()) }
    }
}

impl<T: AttemptReplay> AttemptReplay for MemoReplay<T> {
    fn replay(
        &self,
        table_id: u32,
        table_version: u32,
        seed: &Hash,
        rarity_bits: i64,
    ) -> Result<Replayed, ReplayError> {
        let key = (table_id, table_version, *seed, rarity_bits);
        if let Ok(memory) = self.memory.lock()
            && let Some(answer) = memory.answers.get(&key)
        {
            return *answer;
        }
        let started = std::time::Instant::now();
        let answer = self.inner.replay(table_id, table_version, seed, rarity_bits);
        if started.elapsed() > SLOW_REPLAY {
            tracing::warn!(table_id, took_ms = crate::service::millis(started.elapsed()), "slow attempt replay");
        }
        if let Ok(mut memory) = self.memory.lock() {
            if memory.order.len() >= MEMO_ATTEMPTS
                && let Some(oldest) = memory.order.pop_front()
            {
                memory.answers.remove(&oldest);
            }
            if memory.answers.insert(key, answer).is_none() {
                memory.order.push_back(key);
            }
        }
        answer
    }
}

/// Stand-in engine for unit tests: the trace digest is a hash of the seed and every attempt reaches both rarity thresholds, so
/// chains of the whole 228-row catalogue can be mined in milliseconds. Tests of the real simulators set [`ReferenceReplay`].
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default)]
pub struct TestReplay;

#[cfg(test)]
impl AttemptReplay for TestReplay {
    fn replay(
        &self,
        _table_id: u32,
        _table_version: u32,
        seed: &Hash,
        _rarity_bits: i64,
    ) -> Result<Replayed, ReplayError> {
        Ok(Replayed {
            trace_digest: swanomaly_consensus::lottery::trace_digest(seed),
            wins_block: true,
            wins_share: true,
        })
    }
}

#[cfg(test)]
mod memo_tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Counts the replays it really runs.
    #[derive(Default)]
    struct Counting(AtomicU32);

    impl AttemptReplay for Counting {
        fn replay(&self, table_id: u32, _version: u32, seed: &Hash, rarity_bits: i64) -> Result<Replayed, ReplayError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            if rarity_bits < 0 {
                return Err(ReplayError::Engine);
            }
            Ok(Replayed { trace_digest: *seed, wins_block: table_id.is_multiple_of(2), wins_share: true })
        }
    }

    #[test]
    fn an_attempt_is_replayed_once_and_the_answer_is_the_inner_one() {
        let memo = MemoReplay::new(Counting::default());
        let seed = [7u8; 32];
        let first = memo.replay(1_003, 1, &seed, 30);
        assert_eq!(first, memo.replay(1_003, 1, &seed, 30));
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), 1);
        assert_eq!(first, Ok(Replayed { trace_digest: seed, wins_block: false, wins_share: true }));
        // another table, version, seed or rarity is another attempt
        memo.replay(1_004, 1, &seed, 30).unwrap();
        memo.replay(1_003, 2, &seed, 30).unwrap();
        memo.replay(1_003, 1, &[8u8; 32], 30).unwrap();
        memo.replay(1_003, 1, &seed, 31).unwrap();
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), 5);
        // a failure is remembered too
        assert_eq!(memo.replay(1_003, 1, &seed, -1), Err(ReplayError::Engine));
        assert_eq!(memo.replay(1_003, 1, &seed, -1), Err(ReplayError::Engine));
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), 6);
    }

    #[test]
    fn the_oldest_attempts_leave_when_the_memory_is_full() {
        let memo = MemoReplay::new(Counting::default());
        for i in 0..=i64::try_from(MEMO_ATTEMPTS).unwrap() {
            memo.replay(1_003, 1, &[1u8; 32], 100 + i).unwrap();
        }
        let before = memo.inner.0.load(Ordering::SeqCst);
        // the newest is still remembered, the oldest is replayed again
        memo.replay(1_003, 1, &[1u8; 32], 100 + i64::try_from(MEMO_ATTEMPTS).unwrap()).unwrap();
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), before);
        memo.replay(1_003, 1, &[1u8; 32], 100).unwrap();
        assert_eq!(memo.inner.0.load(Ordering::SeqCst), before + 1);
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    /// ADR 0157 and ADR 0166: the node replays an attempt of each of the seven tables of the mainnet launch set with its reference simulator (a table the build
    /// cannot replay would have every block of it refused). The answer is the same twice and differs from one seed to another.
    /// SWX-01 v2 and FIN-01 v2 (TDDs signed 2026-12-16) are replayable too, next to their v1; which version a chain lists is the genesis file's choice.
    #[test]
    fn the_node_replays_swx_01_v2_and_fin_01_v2_and_they_differ_from_v1() {
        for id in [9001, 15001] {
            let end = crate::calibration::reference_curve_max(id, 2).unwrap();
            let v2 = ReferenceReplay.replay(id, 2, &[1u8; 32], end).unwrap_or_else(|e| panic!("table {id} v2: {e:?}"));
            assert_eq!(
                v2,
                ReferenceReplay.replay(id, 2, &[1u8; 32], end).unwrap(),
                "table {id} v2 is not deterministic"
            );
            let v1 = ReferenceReplay.replay(id, 1, &[1u8; 32], end).unwrap();
            assert_ne!(v2.trace_digest, v1.trace_digest, "table {id}: v1 and v2 share a digest");
        }
    }

    /// ATM-03 v2 (ADR 0163) is the v1 simulator with its own calibration: the same seed gives the same trace digest, and the two
    /// versions carry different curve commitments, so a node cannot mix them up.
    #[test]
    fn atm_03_v2_is_the_v1_simulator_with_its_own_curve() {
        let end = crate::calibration::reference_curve_max(1003, 1).unwrap();
        let v1 = ReferenceReplay.replay(1003, 1, &[3u8; 32], end).unwrap();
        let v2 = ReferenceReplay.replay(1003, 2, &[3u8; 32], end).unwrap();
        assert_eq!(v1.trace_digest, v2.trace_digest, "the simulator is the same");
        assert_ne!(
            crate::calibration::reference_commitment(1003, 1),
            crate::calibration::reference_commitment(1003, 2)
        );
    }

    #[test]
    fn the_node_replays_each_of_the_seven_mainnet_launch_tables() {
        for (id, version) in [(1003, 2), (1004, 1), (9001, 2), (8006, 1), (9004, 1), (15001, 2), (23012, 2)] {
            let end = crate::calibration::reference_curve_max(id, version).unwrap();
            let first =
                ReferenceReplay.replay(id, version, &[1u8; 32], end).unwrap_or_else(|e| panic!("table {id}: {e:?}"));
            assert_eq!(
                first,
                ReferenceReplay.replay(id, version, &[1u8; 32], end).unwrap(),
                "table {id} is not deterministic"
            );
            let other = ReferenceReplay.replay(id, version, &[2u8; 32], end).unwrap();
            assert_ne!(first.trace_digest, other.trace_digest, "table {id}: two seeds, one digest");
        }
    }
}

#[cfg(test)]
mod off_curve_tests {
    use super::*;

    /// A block whose rarity is outside the calibration curve (above its end, or between two steps) is refused whatever the simulator says, but
    /// the simulation used to run first: a forged block of 300 bytes cost a whole simulation, and the refusal ("engine") is not held against the
    /// sender, so nothing stopped a stream of them (H1 of the 2026-12-19 node review). The curve is looked up before the simulator now. The test
    /// compares the time of the two answers on one table, so it holds on a slow or a fast machine.
    #[test]
    fn a_rarity_off_the_curve_is_refused_without_running_the_simulator() {
        let (id, version) = (1003, 2);
        let end = crate::calibration::reference_curve_max(id, version).unwrap();
        let seed = [7u8; 32];
        let time = |rarity: i64| {
            let started = std::time::Instant::now();
            let answer = ReferenceReplay.replay(id, version, &seed, rarity);
            (started.elapsed(), answer)
        };
        let (on_curve, answer) = time(end);
        assert!(answer.is_ok(), "an on-curve rarity is replayed");
        let (above, answer) = time(end + 16);
        assert_eq!(answer, Err(ReplayError::Engine), "above the end of the curve: refused");
        let (between, answer) = time(end - 1);
        assert_eq!(answer, Err(ReplayError::Engine), "between two steps of the curve: refused");
        assert!(above * 20 < on_curve, "above the curve: {above:?} against {on_curve:?} on the curve");
        assert!(between * 20 < on_curve, "between two steps: {between:?} against {on_curve:?} on the curve");
    }
}
