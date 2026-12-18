//! Resumable stepping of ATM-11 v1 for the private platform (ADR 0050 item 3, ADR 0067).
//!
//! Rare-event amplification (adaptive multilevel splitting, GKTL cloning) needs to stop an attempt
//! at any step, copy its full state and continue each copy with its own noise. [`Stepper`] holds
//! that full state (sites, energy windows, the S tracker and the checkpoints written so far) and
//! advances one step at a time with the exact arithmetic of [`crate::Atm11::run`]: started from a
//! seed and driven by that seed's noise stream to the end, it gives the same S, descriptor and
//! trace digest (tested). Driving a copy with another noise stream is a branch.
//!
//! Research only: never used by mining, verification or the Validation Lab, and nothing here
//! changes what `run` computes. Integer arithmetic only (§9.4; the float scan covers this crate).

use swanomaly_fixmath::Fx64;
use swanomaly_prng::Prng;
use swanomaly_tsf::{Checkpoint, Outcome, SimError};

use crate::{
    CHECKPOINT_EVERY, CHECKPOINTS, EPS_IC, F, FIRST_OBSERVED, K, N, State, Tracker, Windows, add_noise, bound,
    checkpoint, rk4_step,
};

/// The full state of an ATM-11 attempt between two steps.
#[derive(Clone)]
pub struct Stepper {
    x: State,
    steps: usize,
    windows: Windows,
    tracker: Tracker,
    checkpoints: [Checkpoint; CHECKPOINTS],
    last_total: i64,
    last_peak: i64,
}

impl core::fmt::Debug for Stepper {
    /// Values never reach a log through `Debug` (hard rule 2).
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Stepper({} steps)", self.steps)
    }
}

impl Stepper {
    /// The state before step 0 of the attempt of `seed` (initial condition from substream 0, C.4).
    #[must_use]
    #[allow(clippy::large_stack_arrays, reason = "the checkpoints of one attempt, as in `Outcome`")]
    pub fn new(seed: &[u8; 32]) -> Stepper {
        let mut ic = Prng::substream(seed, 0);
        Stepper {
            x: core::array::from_fn(|_| F.add(EPS_IC.mul(ic.uniform_symmetric()))),
            steps: 0,
            windows: Windows::new(),
            tracker: Tracker::new(),
            checkpoints: [Checkpoint::EMPTY; CHECKPOINTS],
            last_total: 0,
            last_peak: 0,
        }
    }

    /// The stochastic forcing stream of `seed` (substream 1, C.4). The attempt's own stream is
    /// `noise(seed)`; a branch continues with the stream of a fresh seed.
    #[must_use]
    pub fn noise(seed: &[u8; 32]) -> Prng {
        Prng::substream(seed, 1)
    }

    /// Steps done so far (0 to [`N`]).
    #[must_use]
    pub fn steps(&self) -> usize {
        self.steps
    }

    /// Whether all [`N`] steps are done.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.steps >= N
    }

    /// Advances one step with the forcing drawn from `noise`, in the exact order of `run`.
    pub fn step(&mut self, noise: &mut Prng) -> Result<(), SimError> {
        let n = self.steps;
        if n >= N {
            return Err(SimError::BudgetExceeded);
        }
        rk4_step(&mut self.x);
        add_noise(&mut self.x, noise);
        bound(&mut self.x);
        let total = self.windows.push(&self.x);
        self.tracker.step(n, &self.x, &self.windows, total);
        if (n + 1).is_multiple_of(CHECKPOINT_EVERY) {
            self.checkpoints[(n + 1) / CHECKPOINT_EVERY - 1] = checkpoint(n, &self.x, self.tracker.s)?;
        }
        self.last_total = total;
        self.last_peak = (0..K).map(|k| self.windows.mean(k)).max().unwrap_or(0);
        self.steps = n + 1;
        Ok(())
    }

    /// The largest windowed local energy over sites at the last step (Q32.32 raw), once the last
    /// step is observed (step 271 or later); its maximum over the observed steps is S (C.5).
    #[must_use]
    pub fn peak(&self) -> Option<i64> {
        (self.steps > FIRST_OBSERVED).then_some(self.last_peak)
    }

    /// The total energy Σ ½X² over sites at the last step (Q32.32 raw), `None` before step 0.
    #[must_use]
    pub fn total_energy(&self) -> Option<i64> {
        (self.steps > 0).then_some(self.last_total)
    }

    /// S so far (Q32.32 raw), once a step is observed.
    #[must_use]
    pub fn running_s(&self) -> Option<i64> {
        (self.steps > FIRST_OBSERVED).then_some(self.tracker.s)
    }

    /// The step at which S was reached so far (n*).
    #[must_use]
    pub fn peak_step(&self) -> usize {
        self.tracker.n_star
    }

    /// Site values at the last step (Q32.32).
    #[must_use]
    pub fn sites(&self) -> &[Fx64; K] {
        &self.x
    }

    /// Writes the outcome of a finished attempt (checkpoints, S, descriptor) into `out`.
    pub fn finish(&self, out: &mut Outcome<CHECKPOINTS>) -> Result<(), SimError> {
        if !self.is_finished() {
            return Err(SimError::Unsupported);
        }
        out.checkpoints = self.checkpoints;
        out.extreme_s = Fx64::from_raw(self.tracker.s);
        out.descriptor = self.tracker.descriptor();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Atm11, ROBUST_LEAD};
    use swanomaly_tsf::Simulator;

    fn seed(i: u32) -> [u8; 32] {
        swanomaly_primitives::hash::tagged_hash_parts(
            swanomaly_primitives::tags::GOLDEN,
            &[&1011u32.to_le_bytes(), &1u32.to_le_bytes(), &i.to_le_bytes()],
        )
    }

    fn run_stepper(seed: &[u8; 32]) -> (Stepper, i64) {
        let mut st = Stepper::new(seed);
        let mut noise = Stepper::noise(seed);
        let mut s = i64::MIN;
        while !st.is_finished() {
            st.step(&mut noise).unwrap();
            if let Some(p) = st.peak() {
                s = s.max(p);
            }
        }
        (st, s)
    }

    #[test]
    fn stepping_reproduces_the_reference_run() {
        for i in 0..3 {
            let (st, s) = run_stepper(&seed(i));
            let (mut a, mut b) = (Outcome::default(), Outcome::default());
            Atm11::run(&seed(i), &mut a).unwrap();
            st.finish(&mut b).unwrap();
            assert_eq!(a.trace_digest(), b.trace_digest());
            assert_eq!((a.extreme_s, a.descriptor), (b.extreme_s, b.descriptor));
            // The running maximum of the per-step peak is S.
            assert_eq!(s, a.extreme_s.raw());
            assert_eq!(st.running_s(), Some(s));
        }
    }

    #[test]
    fn copies_branch_and_replay_deterministically() {
        let sd = seed(5);
        let mut st = Stepper::new(&sd);
        let mut noise = Stepper::noise(&sd);
        assert_eq!((st.peak(), st.total_energy(), st.running_s()), (None, None, None));
        for _ in 0..(FIRST_OBSERVED + ROBUST_LEAD) {
            st.step(&mut noise).unwrap();
        }
        assert!(st.peak().is_some() && st.total_energy().is_some());
        let mut unfinished = Outcome::default();
        assert_eq!(st.finish(&mut unfinished), Err(SimError::Unsupported));
        // Two copies with the same fresh stream agree; another stream diverges.
        let other = seed(99);
        let (mut a, mut b, mut c) = (st.clone(), st.clone(), st.clone());
        // c continues with the attempt's own stream where it stands; a and b with a fresh stream.
        let (mut na, mut nb, mut nc) = (Stepper::noise(&other), Stepper::noise(&other), noise);
        while !a.is_finished() {
            a.step(&mut na).unwrap();
            b.step(&mut nb).unwrap();
            c.step(&mut nc).unwrap();
        }
        assert_eq!(a.step(&mut na), Err(SimError::BudgetExceeded));
        let (mut oa, mut ob, mut oc) = (Outcome::default(), Outcome::default(), Outcome::default());
        a.finish(&mut oa).unwrap();
        b.finish(&mut ob).unwrap();
        c.finish(&mut oc).unwrap();
        assert_eq!(oa.trace_digest(), ob.trace_digest());
        assert_ne!(oa.trace_digest(), oc.trace_digest());
        // The copy continued with the attempt's own stream is the attempt itself.
        let mut reference = Outcome::default();
        Atm11::run(&sd, &mut reference).unwrap();
        assert_eq!(oc.trace_digest(), reference.trace_digest());
        // Checkpoints before the branch are shared.
        let shared = (FIRST_OBSERVED + ROBUST_LEAD) / CHECKPOINT_EVERY;
        assert_eq!(oa.checkpoints[..shared], oc.checkpoints[..shared]);
        assert_eq!(st.sites().len(), K);
        assert!(st.peak_step() >= FIRST_OBSERVED);
    }
}
