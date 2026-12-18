//! Fixed-step classic RK4: the ATM-11 integrator (Appendix C.8) generalised to any state dimension
//! and any right-hand side (IND-01, IND-06, AGR-03, MAT-02, SOC-07, URB-01, URB-06, LOG-05,
//! FIN-10 option A, INS-04).
//!
//! The operation order is exactly ATM-11's, so a table that freezes the same constants gets the
//! same bits (a test replays ATM-11 step for step):
//!
//! ```text
//! k1 = f(t, x)
//! k2 = f(t + h/2, x + (h/2)·k1)
//! k3 = f(t + h/2, x + (h/2)·k2)
//! k4 = f(t + h,   x + h·k3)
//! x  = x + (h/6)·(k1 + 2 k2 + 2 k3 + k4)
//! ```
//!
//! with Q32.32 products floored, `h/2` and `h/6` frozen constants ([`Rk4::from_constants`], the
//! C.8 convention: real value × 2^32 rounded to nearest) or floor divisions of h ([`Rk4::new`]).
//! Stochastic forcing, when a TDD has it, is added after the step ([`add_gaussian_noise`]), and
//! hard bounds are applied by [`clamp_state`], as ATM-11 does.

use swanomaly_fixmath::Fx64;

use crate::uniform::{UniformSource, normal_pair};

/// A right-hand side dx/dt = f(t, x) on D states.
pub trait OdeSystem<const D: usize> {
    /// f(t, x).
    fn derivative(&self, t: Fx64, x: &[Fx64; D]) -> [Fx64; D];
}

/// A step size h with its frozen h/2 and h/6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rk4 {
    dt: Fx64,
    half_dt: Fx64,
    dt_sixth: Fx64,
}

fn axpy<const D: usize>(x: &[Fx64; D], a: Fx64, d: &[Fx64; D]) -> [Fx64; D] {
    core::array::from_fn(|k| x[k].add(a.mul(d[k])))
}

impl Rk4 {
    /// Step h with h/2 and h/6 by floor division of h.
    #[must_use]
    pub fn new(dt: Fx64) -> Rk4 {
        Rk4 { dt, half_dt: dt.div_int(2), dt_sixth: dt.div_int(6) }
    }

    /// Step h with frozen h/2 and h/6 (as ATM-11's `HALF_DT` and `DT_SIXTH`).
    #[must_use]
    pub const fn from_constants(dt: Fx64, half_dt: Fx64, dt_sixth: Fx64) -> Rk4 {
        Rk4 { dt, half_dt, dt_sixth }
    }

    /// h.
    #[must_use]
    pub const fn dt(&self) -> Fx64 {
        self.dt
    }

    /// One step from time t: x ← x + (h/6)(k1 + 2k2 + 2k3 + k4).
    pub fn step<S: OdeSystem<D>, const D: usize>(&self, system: &S, t: Fx64, x: &mut [Fx64; D]) {
        let t_half = t.add(self.half_dt);
        let k1 = system.derivative(t, x);
        let k2 = system.derivative(t_half, &axpy(x, self.half_dt, &k1));
        let k3 = system.derivative(t_half, &axpy(x, self.half_dt, &k2));
        let k4 = system.derivative(t.add(self.dt), &axpy(x, self.dt, &k3));
        for k in 0..D {
            let sum = k1[k].add(k2[k].mul_int(2)).add(k3[k].mul_int(2)).add(k4[k]);
            x[k] = x[k].add(self.dt_sixth.mul(sum));
        }
    }

    /// `steps` steps from t0 (time of step n is t0 + n·h, computed by multiplication so it does
    /// not drift); `observe(n, t_after, x)` runs after each step.
    pub fn integrate<S: OdeSystem<D>, const D: usize>(
        &self,
        system: &S,
        t0: Fx64,
        x: &mut [Fx64; D],
        steps: u32,
        mut observe: impl FnMut(u32, Fx64, &[Fx64; D]),
    ) {
        for n in 0..steps {
            let t = t0.add(self.dt.mul_int(i64::from(n)));
            self.step(system, t, x);
            observe(n, t.add(self.dt), x);
        }
    }
}

/// Adds `scale · ξ` to every state, ξ standard normals drawn by Box–Muller pairs in state order
/// (ATM-11 C.4: pair j feeds states 2j and 2j + 1). With an odd count the second value of the
/// last pair is discarded (engine convention, ADR 0057).
pub fn add_gaussian_noise<S: UniformSource + ?Sized>(x: &mut [Fx64], scale: Fx64, src: &mut S) {
    for pair in x.chunks_mut(2) {
        let (a, b) = normal_pair(src);
        for (v, xi) in pair.iter_mut().zip([a, b]) {
            *v = v.add(scale.mul(xi));
        }
    }
}

/// Clamps every state to [−bound, bound] (ATM-11's release behaviour; ATM-11 also debug-asserts).
pub fn clamp_state(x: &mut [Fx64], bound: Fx64) {
    for v in x {
        *v = Fx64::clamp(*v, bound.neg(), bound);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{CheckpointWriter, trace_digest};
    use alloc::vec::Vec;
    use swanomaly_fixmath::trans;
    use swanomaly_prng::Prng;
    use swanomaly_tsf::{Outcome, Simulator, TraceSink};
    use table_atm_11_v1 as atm;

    /// dx/dt = −x.
    struct Decay;
    impl OdeSystem<1> for Decay {
        fn derivative(&self, _t: Fx64, x: &[Fx64; 1]) -> [Fx64; 1] {
            [x[0].neg()]
        }
    }

    /// Harmonic oscillator x' = v, v' = −x.
    struct Oscillator;
    impl OdeSystem<2> for Oscillator {
        fn derivative(&self, _t: Fx64, x: &[Fx64; 2]) -> [Fx64; 2] {
            [x[1], x[0].neg()]
        }
    }

    /// dx/dt = cos t (time-dependent; x(t) = sin t).
    struct Forced;
    impl OdeSystem<1> for Forced {
        fn derivative(&self, t: Fx64, _x: &[Fx64; 1]) -> [Fx64; 1] {
            [trans::cos(t)]
        }
    }

    fn error_at_one<S: OdeSystem<D>, const D: usize>(sys: &S, x0: [Fx64; D], steps: u32, exact: [Fx64; D]) -> i64 {
        let mut x = x0;
        Rk4::new(Fx64::ONE.div_int(i64::from(steps))).integrate(sys, Fx64::ZERO, &mut x, steps, |_, _, _| {});
        (0..D).map(|k| x[k].sub(exact[k]).abs().raw()).max().unwrap_or(0)
    }

    /// Order 4: halving h divides the global error by 2^4 = 16 (ratio checked in [12, 21]).
    fn assert_order_four(errors: &[i64]) {
        for w in errors.windows(2) {
            assert!(w[1] * 12 <= w[0] && w[0] <= w[1] * 21, "errors {errors:?}");
        }
    }

    #[test]
    fn rk4_converges_at_order_four_on_analytic_odes() {
        let e = trans::exp(Fx64::ONE.neg());
        let decay: Vec<i64> = [4u32, 8, 16].iter().map(|&n| error_at_one(&Decay, [Fx64::ONE], n, [e])).collect();
        assert_order_four(&decay);
        let (s, c) = trans::sin_cos(Fx64::ONE);
        let osc: Vec<i64> = [4u32, 8, 16]
            .iter()
            .map(|&n| error_at_one(&Oscillator, [Fx64::ONE, Fx64::ZERO], n, [c, s.neg()]))
            .collect();
        assert_order_four(&osc);
        let forced: Vec<i64> = [1u32, 2, 4].iter().map(|&n| error_at_one(&Forced, [Fx64::ZERO], n, [s])).collect();
        assert_order_four(&forced);
    }

    /// Lorenz-96 tendency, as ATM-11 C.2 (the test re-states it; the table keeps its own).
    struct Lorenz96;
    impl OdeSystem<{ atm::K }> for Lorenz96 {
        fn derivative(&self, _t: Fx64, x: &[Fx64; atm::K]) -> [Fx64; atm::K] {
            const K: usize = atm::K;
            core::array::from_fn(|k| {
                let (kp1, km1, km2) = (x[(k + 1) % K], x[(k + K - 1) % K], x[(k + K - 2) % K]);
                kp1.sub(km2).mul(km1).sub(x[k]).add(atm::F)
            })
        }
    }

    struct Recorder(Vec<[Fx64; atm::K]>);
    impl TraceSink for Recorder {
        fn step(&mut self, _step: u32, state: &[Fx64]) {
            self.0.push(core::array::from_fn(|k| state[k]));
        }
    }

    #[test]
    fn generic_rk4_reproduces_atm11_bit_for_bit() {
        let seed = [0x5Au8; 32];
        let mut sink = Recorder(Vec::new());
        let mut out = Outcome::default();
        atm::Atm11::run_traced(&seed, &mut out, &mut sink).unwrap();
        let rk4 = Rk4::from_constants(atm::DT, atm::HALF_DT, atm::DT_SIXTH);
        let mut ic = Prng::substream(&seed, 0);
        let mut noise = Prng::substream(&seed, 1);
        let mut x: [Fx64; atm::K] = core::array::from_fn(|_| atm::F.add(atm::EPS_IC.mul(ic.uniform_symmetric())));
        assert_eq!(sink.0.len(), atm::N);
        for (n, expected) in sink.0.iter().enumerate() {
            rk4.step(&Lorenz96, Fx64::ZERO, &mut x);
            add_gaussian_noise(&mut x, atm::SIGMA_SQRT_DT, &mut noise);
            clamp_state(&mut x, atm::X_BOUND);
            assert_eq!(&x, expected, "step {n}");
        }
        // The ATM-11 constants are the floor divisions of DT, so `new` agrees too.
        assert_eq!(Rk4::new(atm::DT), rk4);
    }

    #[test]
    fn odd_dimension_noise_discards_the_last_second_value() {
        let mut x = [Fx64::ZERO; 3];
        add_gaussian_noise(&mut x, Fx64::ONE, &mut Prng::substream(&[1; 32], 1));
        let mut p = Prng::substream(&[1; 32], 1);
        let (a, b) = p.standard_normal_pair();
        let (c, _) = p.standard_normal_pair();
        assert_eq!(x, [a, b, c]);
        let mut y = [Fx64::from_int(100), Fx64::from_int(-100), Fx64::ONE];
        clamp_state(&mut y, Fx64::from_int(64));
        assert_eq!(y, [Fx64::from_int(64), Fx64::from_int(-64), Fx64::ONE]);
    }

    /// A noisy oscillator run with 64 checkpoints (Q8.8 states, as ATM-11).
    fn scenario_digest(seed: &[u8; 32]) -> [u8; 32] {
        let rk4 = Rk4::new(Fx64::from_ratio(1, 20));
        let mut src = Prng::substream(seed, 1);
        let mut x = [Fx64::ONE, Fx64::ZERO];
        let mut cps = Vec::new();
        for block in 0..64u32 {
            rk4.integrate(&Oscillator, Fx64::ZERO, &mut x, 32, |_, _, _| {});
            add_gaussian_noise(&mut x, Fx64::from_ratio(1, 10), &mut src);
            let mut w = CheckpointWriter::new();
            w.u32(block).q8_8(x[0]).q8_8(x[1]).fx64(x[0]);
            cps.push(w.finish().unwrap());
        }
        trace_digest(&cps)
    }

    #[test]
    fn same_seed_same_trace() {
        let a = scenario_digest(&[1; 32]);
        assert_eq!(a, scenario_digest(&[1; 32]));
        // Pinned regression vector.
        assert_eq!(hex::encode(a), "85b357032409aeef149c300cd7e903f156c92e96678d5fc1fe09c5a34ce1efa3");
        assert_ne!(a, scenario_digest(&[2; 32]));
    }
}
