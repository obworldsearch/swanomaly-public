# ATM-03 v2 — Extreme rainfall (reference simulator)

Version 2 is the simulator of v1 unchanged (ADR 0163, founder's choice "ATM-03 v2"): the version number, the golden vectors (seeded by table and version) and the calibration curve (a campaign of 10^6 attempts on the v2 seeds, ADR 0145) are what differ. The rest of this file is v1's and applies to both. The TDD is `docs/tdd/ATM-03-v1.md`, unchanged.

Do not publish or share outside the private repository
(§0).

This crate implements `docs/tdd/ATM-03-v1.md`, signed under the founder's delegation (ADR 0055)
with the recommendations of `docs/tdd/DECISIONS-batch1.md`: July parameters, 32 × 32 points 2 km
apart, buffers 250 km and 20 km, 240 h spin-up and 768 observed hours, caps at mean + 10 standard
deviations, day of year with 1 January = 1, robustness ε = 0.05. Adopted proposals stay proposals
(ADR 0055 §2). The table runs on devnet only until the whole master brief §2 check list passes and
the founder activates it.

## Status (master brief §2)

| Check | State |
| --- | --- |
| 1 TDD | signed (delegated, ADR 0055); no UNVERIFIED row; OPEN rows are adopted design choices |
| 2 Manifest | `manifest.toml`: class S in the catalogue; measured cost in `[measurement]` (see below); noise-driven rule; safety P |
| 3 Simulator | `src/lib.rs` (shares `swanomaly-engines` exponential draws and checkpoint writer) |
| 4 CPU / GPU | CPU reference only; no engine library (`engine/`) yet; no GPU kernel |
| 5 Conformance | 1,000 golden vectors in `golden/v2.json`, verified bit for bit by `just conformance` |
| 6 Calibration | devnet only: 262,144 direct attempts (`src/calibration.rs`); the 10⁸ testnet pass and rare-event splitting are to do |
| 7 Validation Lab | noise-driven rule (ADR 0048), `catalog` test `atm03_manifest_rule_matches_its_simulator`; persistence share measured below |
| 8 Hunt / Brain | MAP-Elites axes d2 × d3, Brain early features and explanation decoder in `swanomaly-catalog` |
| 9 Safety | class P proposed by the TDD; no separate safety review yet |
| 10 Card | not written |

## Points the TDD leaves to the implementation

The reference fixes each point below so that every engine computes the same bits. The domain
reviewer confirms each one or changes it; any change regenerates the golden vectors and the
calibration.

1. **Grid coordinates.** Point (i, j) sits at x = 2i + 1, y = 2j + 1 km (i, j = 0 … 31), so the
   location descriptors 2x/L − 1 lie in (−1, 1). Index p = 32 j + i (row-major); ties of S go to the
   earliest hour, then the lowest p.
2. **Calendar.** Observed hour 0 is 1 July 00:00 (day of year 182 in a 365-day year); the run ends
   on 2 August 00:00. The temperature series runs from day −60 (2 May) with a = 0 before it.
   T̄ is the mean of 19.3 − 1.48 (2.1 sin(2πt/365) + 4.7 cos(2πt/365)) over t = 182 … 212.
3. **Rain in the Tmax regression.** R_t is the domain-mean daily rain of the observed day (one Tmax
   series per attempt, used by the checkpoints and by descriptor 8). Altitude is 0 m.
4. **Storm generation.** Storm origins of type i start at −240 h and follow exponential gaps of
   mean 1/Λ_i over the extended square [−250, 314]² km; storms with origin ≥ 768 h are not drawn.
   Per storm: gap, x, y, radius (one word each, substream i). A storm whose bounding square misses
   the cell domain [−20, 84]² km has no cells and uses no substream.
5. **Cells.** Cell centres cover the intersection of the storm's bounding square with the cell
   domain (TDD §4, literal reading). Cells centred outside the bounding square but whose disc
   reaches the storm disc are not generated: a small edge truncation, measured below through the
   mean point rainfall. Per cell: x spacing, y, radius, lag, lifetime, intensity (one word each).
6. **Caps.** Storm caps ⌈μ + 10√μ⌉ over 1,008 h: 21 (type 1) and 215 (type 2). Cell cap per
   storm ⌈μ + 10√μ⌉ with μ = ζ_c × rectangle area, computed in Q32.32. Truncations are counted.
7. **Coverage.** A point rains when its distance to the cell centre is ≤ the cell radius and its
   distance to the storm centre is ≤ the storm radius. Depth per hour = intensity × overlap of
   [t_s, t_e) with [h, h + 1), floored to Q16.16 mm; bins saturate at i32.
8. **Robustness.** One standard normal per generated cell, in generation order (type-1 storms,
   then type-2 storms, each storm's cells in order), Box–Muller pairs from substream 16 + j,
   truncated at ±3; intensity × (1 + 0.05 ξ). The TDD §13 sentence "replaces substream 0 by
   substream 16 + j" predates founder decision 2 and is not followed (§7 is).
9. **Checkpoint fields.** "Storms generated so far" counts storms of both types with origin
   before the end of the checkpoint hour. Block maxima hold partial sums before hour 23.
10. **Descriptor constants.** μ_S, s_S, μ_r, s_r, s_T come from the devnet calibration; s_T is the
    standard deviation of Tmax on the day of h* minus T̄.

## Context references to verify (ADR 0072)

None: the TDD has no UNVERIFIED row.

## Frozen constants

Q32.32 values rounded to nearest from exact rational arithmetic (60 digits; π to 60 digits):
1/Λ_i = 2π / (λ_i φ_s² A_ext) with A_ext = 564² km², ζ_c = ν φ_c² / (2π), 1/φ_s, 1/φ_c, 1/β_i,
1/η_i, θ, √3.7, the AR(4) and regression coefficients, 2π/365. `frozen_constants_match_the_tdd`
checks every one against the TDD values.

## Measurements (devnet, 2026-11-25)

- **Cost.** 26,966,574 cycles per attempt on average (median 26,482,646, p99 44,178,873), wall
  time × nominal clock on one core; the same method gives ATM-11 v1 24,195,306. Both read above the
  class S budget of 2 × 10⁷ with this method; the catalogue class is unchanged and the question is
  with the founder. The cost is dominated by about 15,000 cells × 5 fixed-point logarithms.
- **Calibration** (262,144 attempts, 1,628 s on 3 cores): mean S 62.824 mm; levels measured to
  15 bits, extrapolated above; curve commitment 132962a7….
- **Model checks.** Storms per attempt 3.063 (type 1, expected Λ₁ × 1,008 h = 3.070) and 109.697
  (type 2, expected 109.719); 14,812 cells per attempt (max 42,562); 0 cap truncations; mean
  observed Tmax 26.715 °C against T̄ = 26.719 °C. Mean point rainfall 0.0770 mm h⁻¹ against the
  Neyman–Scott mean Σ λ_i ν θ / η_i = 0.0804 mm h⁻¹: 4.2 % below, the edge truncations of points 4
  and 5 (storm discs beyond b_s, cells beyond b_c or outside the bounding square, storms before
  the spin-up); for the reviewer.
- **Real-data check.** The TDD names no published statistic the table must reproduce (the fit of
  Cowpertwait et al. targets gauge moments that are not in the TDD); open for the founder.
- **Robustness (ADR 0048).** 250 of 65,536 attempts reach Cal(8 bits); share persisting (≥ 6 of 8
  variants at Cal(6 bits)): 100 % at ε = 0.05 and 0.1, 99.2 % at 0.2, 96.0 % at 0.3. The shared
  rule asks for 50–95 % and to double ε until it holds, but ε above 1/3 makes 1 + ε ξ negative
  with ξ truncated at ±3, so the band is unreachable for this multiplicative noise. **Decided
  under delegation (ADR 0085): ε stays 0.05 and a persistence above 95 % is accepted** (note in
  ADR 0048).
- **Cost class (ADR 0085).** Measured above S under load (wall time × nominal clock); no class
  change until a quiet-machine reference measurement; to re-measure.

## Tools

```
swanomaly-conformance bench --table atm-03 --attempts 200
swanomaly-conformance calibrate --table atm-03 --attempts 262144 --out src/calibration.rs
swanomaly-conformance table ATM-03-V2 golden --count 1000 --out golden/v2.json
swanomaly-conformance table ATM-03-V2 verify golden/v2.json
swanomaly-conformance persistence --table atm-03 --eps 214748365,429496730,858993459,1288490189 --events 256
```
