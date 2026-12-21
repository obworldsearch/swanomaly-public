# SWX-04 v1 — Ionospheric blackout (reference simulator)

Implements `docs/tdd/SWX-04-v1.md` (valid v1, signed by delegation, ADR 0055): D-region absorption
by solar flares (D-RAP, NOAA SWPC 2010) under a Poisson flare process at the cycle-average R1 rate,
with the truncated power-law peak flux of Veronig et al. (2002), on the shared marked-Poisson engine
(ADR 0057). Devnet only.

## Status

| Item | State |
| --- | --- |
| Reference simulator | done (32-day window, 64 slots, 64 checkpoints of 23 bytes) |
| Known cases and real-data check (TDD §12) | pass, one TDD inconsistency (below) |
| Golden vectors | 1,000 in `golden/v1.json` (calibrated build) |
| Calibration | devnet: 2^20 attempts, measured to 17 bits, linear extrapolation to 40 bits |
| Cost | 1.4 × 10⁵ cycles mean, 3.9 × 10⁵ p95 (ATM-11 on the same loaded host: 4.7 × 10⁷): class S |
| Robustness (noise-driven) | ε = 10⁻³: 111 of 128 events at 8 bits persist (86 %, inside 50–95 %) |

## Known cases (`cargo test --release -p table-swx-04-v1 -- --ignored` and unit tests)

1. D-RAP anchors: HAF 15.000 and 25.000 MHz at M1 and X1; recovery 24.7 and 58.4 min; cap fractions
   0.209, 0.353, 0.418 and exposures 5.2, 20.6, 78.5 at M1, X1, Fmax, as TDD §2. **The formula
   HAF = 10 log₁₀ F + 65 gives 21.99 MHz at M5 and 31.99 MHz at X5, not the 20 and 30 MHz listed in
   TDD §2**: the M5/X5 anchors do not follow from the TDD's own formula (point for the reviewer;
   the formula is implemented).
2. 2^16 windows: mean S 162.03 (TDD 162), standard deviation 51.71 (52), 15.89 flares per window
   (15.93).
3. Per-cycle counts from the simulated fluxes: ≥ M5 330.6, ≥ X1 151.5, ≥ X10 7.70, ≥ X20 0.92 (TDD
   331/151/7.5/1.0; NOAA 350/175/8/< 1, within 6–14 % above M5, X1, X10); slope recovered from the
   mean ln F by the truncated-Pareto moment: α = 2.1102 (Veronig et al. 2002: 2.11).

## Calibration (devnet)

μ_S = 162.32, s_S = 51.95. Cal(8) = 329.4, Cal(12) = 395.5, Cal(16) = 453.2 (measured); Cal(20) =
511.0, Cal(32) = 687.7, Cal(40) = 805.6 (extrapolated; deep thresholds are bursts of X-class flares
beyond the constant-rate model, as TDD §12.1 warns).

## Points the TDD leaves open (fixed here)

1. Rate 2,000 flares ≥ M1 per 11 × 365.25 days = 8,000/16,071 per day; times in days, checkpoints
   at (k + 1)/2 days.
2. Flux drawn as F/Fmin on [1, 239] (Fmax/Fmin = 2.39 × 10⁻³/10⁻⁵) with index α − 1 = 1.11.
3. Per slot the variant perturbs the arrival word, then the flux word (one variant stream).
4. Descriptor 4 uses cos χ_max = 1 − 2a of the largest cap, arccos by 40 bisection steps on cos.

## Context references to verify (ADR 0072)

None.
