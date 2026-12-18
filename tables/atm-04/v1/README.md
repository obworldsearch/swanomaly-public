# ATM-04 v1 — Tropical cyclone intensity (reference simulator)

Implements `docs/tdd/ATM-04-v1.md` (valid v1, signed by delegation, ADR 0055): the fast intensity
simulator of Emanuel (2017) in a synthetic environment (random-phase shear series of Emanuel et al.
2006, per-attempt potential intensity, mixed-layer depth and translation speed in the published
ranges). Devnet only. Built 2026-12-01 (ADR 0112).

## Status (kept current; nothing below is claimed before it ran)

| Item | State |
| --- | --- |
| Reference simulator | done (5,376 leap-frog steps, 64 checkpoints of 32 bytes); 5 unit tests pass, 3 research tests `--ignored` |
| Shear fit (TDD row 19, CALIBRATED) | done: see Results |
| Open rows | adopted as proposals, marked below; decision FQ-258 |
| Clonable state (AI plan, stage 1) | `State` (`new`, `advance_to`, `resume`, `finish`): the leap-frog pair, the held shear, the environment with the wind phases, the 24-hour history. A run cut anywhere and continued from a clone is bit-identical (tested at 8 cuts × 8 seeds); `resume` shifts the future wind phases by ε·v from a fresh seed (the robustness perturbation, decision 2, applied mid-run), a zero shift is an identity. The model is not chaotic and its environment is a smooth function of its phases: how well this serves a rare-event algorithm is for the AI protocol to measure, not claimed here. Private platform only; no TDD value changed. |
| Golden vectors, calibration, cost | see Results |

## Proposals adopted for the OPEN rows (README of docs/analysis/atm04-atm06-open-items-2026-12-01.md)

1. **RH₆₀₀ (row 21c):** not drawn; every attempt starts at m₀ = 1 (the cap of m₀ = 1.2 RH₆₀₀).
   The TDD reserves two words of substream 0 for other draws; they stay unused.
2. **V_p fluctuations (row 21d):** none; V_p constant per attempt, uniform in 40–100 m/s.
3. **Translation in S (row 24):** none; S = the model V.
4. **Run length (row 26):** 5,376 steps (14.9 days).
5. **Central pressure (row 16):** none in v1.
6. **Latitude φ of Willoughby's R_max (Eq. 7a):** the TDD names φ but gives no value or range, so this
   is a further open item found while building: provisional 20°, it only shifts descriptor 3 by a
   constant factor (it does not enter S or the rarity). FQ-258.
7. **Robustness ε (decision 2, "a design choice"):** provisional 10⁻³ (the shared default), to be set by
   the persistence procedure after calibration.

## Conventions fixed here (the TDD leaves them open)

1. **Synthetic winds.** The model uses only the shear. The four series (u850, v850, u250, v250) enter
   through `(a_u (F_u250 − F_u850), a_v (F_v250 − F_v850))` with zero means; `F` is unit variance (row 17).
   Evaluated at t = j/45 days for j = 0 … 671, held between updates.
2. **Genesis rejection (row 18).** A fixed-slot attempt cannot be dropped: an attempt whose shear at
   t = 0 exceeds 12 m/s has S = 0, V = 0 and zero descriptors.
3. **Leap-frog.** First step Euler forward, then `x(n+1) = x(n−1) + 2 K g(x(n))` with K = ½ (C_D/h) Δt,
   Asselin filter 0.1 on the middle level; V ≥ 0 and m in [0, 1] enforced; z ≤ 32 in α.
4. **Descriptor 2 (pressure).** Eq. 16 gives ln(p₀/p_eyewall) = ½ V²/(R_d T_s) and the TDD gives neither
   T_s nor p₀; the constant cancels in the calibrated normalisation, so the dimension is built on
   ½ S² (it is therefore a monotone function of dimension 1: a weakness of the descriptor, said here).
5. **Normalisations of descriptors 2 and 4** (μ_p, s_p, μ_r, s_r) are measured over the 2^16 golden
   seeds by `descriptor_constants` and frozen in `src/frozen.rs` (the generated calibration only holds
   μ_S and s_S).

## Shear fit (row 19), protocol written in the test before the result

The shear vector is `(a_u X, a_v Y)`; the quartiles scale with the amplitude, so the ratio
r = a_v/a_u is bisected until Q3/Q1 of the magnitude equals 11.0/4.5, then the amplitude is set so
that Q1 = 4.5 m/s. Samples: the 672 updates of 2^12 attempts. Accepted when both quartiles are within
0.05 m/s. A zero-mean isotropic pair cannot reach the target (Q3/Q1 = 2.147 at r = 1 against 2.444
wanted); r = 0 gives 3.669, so an anisotropic pair does.

## Results

**Shear fit, 2026-12-01:** r = 0.42014, a_u = 5.99955 m/s, a_v = 2.52063 m/s; quartiles of the fitted
shear 4.5000 and 11.0000 m/s (target 4.5 and 11.0): accepted. Frozen in `src/frozen.rs`. The fit
reproduces the published interquartile range of the shear around cyclones; it is not a validation of
the intensity.

**Model behaviour (`intensity_against_potential_intensity_and_shear`, 2^12 seeds):** 3,305 attempts
accepted at genesis (81 %); mean S/V_p = 0.642; 0.717 where the shear at the peak is below 5 m/s
(1,780 attempts) and 0.472 where it is above 9 m/s (370 attempts): stronger shear gives weaker storms,
as the model intends. No comparison with observed intensities was made: none is in the TDD §12 list
beyond the model's own published behaviour, which is not reproduced here.

**Descriptor constants (2^16 golden seeds, 52,606 accepted):** ½ S²: mean 1208.92, s 850.41;
largest 24 h increase of V: mean 28.107, s 14.173 m/s.


**Calibration, golden vectors and cost (2026-12-01):** devnet campaign of 2^20 attempts in 1,102 s,
curve of 577 levels (cal_min 8 to cal_max 40 bits), commitment 5f630b2d…d27d; 1,000 golden vectors,
1000/1000 match bit for bit; cost 6.4 ms mean, 7.6 ms p95 per attempt, 1.28 × 10⁷ cycles mean and
1.52 × 10⁷ p95 at 1,996 MHz: class S (the TDD estimated 10⁷ and class M). The manifest says M; to be
set to S if the founder prefers the measured class (FQ-258). Persistence of the robustness variants
(ε) not measured yet.
