# SPA-06 v1 — Superflare (reference simulator)

Do not publish or share outside the private repository
(§0).

This crate implements `docs/tdd/SPA-06-v1.md`, signed by delegation (ADR 0055): a stellar free
energy that grows steadily and drops by random flares (Wheatland 2008, 2009, δ = 0), run for 1,000
years. S is log₁₀ of the largest flare energy in erg. Adopted proposals stay proposals; devnet only
until the whole master brief §2 check list passes and the founder signs (ADR 0055 §2, ADR 0072).

## Calibrated constants (rows 14–19, decision sheet batch 7)

| Constant | Value | From |
| --- | --- | --- |
| γ | 1.8 | published combined solar–stellar index (the model's power-law index is γ; check 3) |
| E_c | 10³⁰ erg | design |
| ⟨E⟩ | 10³⁵ erg, so ⟨Ē⟩ = 10⁵ and r̄ = 0.02 | starspot bound, Eq. 38 |
| T | 1,000 years | design |
| Slots | 8,192 | design; mean 2,328 candidates per run |
| T in model units | 93,127.658 (`RUN_TIME`) | rate of flares ≥ 10³⁴ erg, once per 800 years |

`RUN_TIME` comes from `time_unit_calibration` (4,096 runs of 100,000 candidates, 217,735 flares of
at least 10³⁴ erg: relative standard error 0.21 %), so one unit E_c/β₀ is 1.0738 × 10⁻² years. It is
a measured calibration: another campaign would give a value within that error, and the golden vectors
are tied to this one.

## Status (master brief §2)

| Check | State |
| --- | --- |
| 1 TDD | signed by delegation (ADR 0055); valid v1; row 27 to be read before any activation beyond devnet |
| 2 Manifest | `manifest.toml`: mean 2.83 ms, p95 3.39 ms per attempt on one thread (1,000 attempts); 5.6 × 10⁶ cycles mean at the 1,996 MHz cpuinfo clock, 3.5 × 10⁶ scaled to ATM-11 = 1.4 × 10⁷. Class S |
| 3 Simulator | `src/lib.rs` (`Spa06`), deterministic, integers and fixed point only (float scan), with `run_perturbed` |
| 4 CPU / GPU | the reference simulator through `ReferenceEngine`; **no C-ABI engine library and no GPU kernel** |
| 5 Conformance | 1,000 golden vectors in `golden/v1.json`, 1,000 of 1,000 bit for bit (`just conformance`). **Cross-platform runs and certification p95 not done** (mining is not wired for this table) |
| 6 Calibration | **pass 1 not met.** Done: 1,048,576 local attempts; the checks below pass; μ_S = 34.262, s_S = 0.410; levels measured up to 17 bits, linear extrapolation to 40 bits; Cal(8) 35.076, Cal(16) 35.184, Cal(24) 35.254, Cal(40) 35.408; report plot `calibration.svg`; **extreme-value fit accepted**. **Missing:** the splitting that TDD §12 asks for (it dies out, below), and a curve consistent with the fit above 19 bits. The 10⁸ testnet pass is to do |
| 7 Validation Lab | rule from `[robustness]`; the Lab runs it on a real event found by search and flags a tampered record (catalogue tests). **No planted-event set of brief §3** |
| 8 Unknown Hunt | MAP-Elites axes energy (d1) × release fraction (d3), 10 bins; Brain early features: largest flare after 1/16, 1/8 and 1/4 of the run |
| 9 Safety | class P; review record empty |
| 10 Card | `CARD.md` |

## Known-result checks (TDD §12; `src/tests.rs`)

1. The two analytic cases of Wheatland (2008, Sect. 2.3), run through the table's thinning loop with
   their own rate laws: 40,000 well-separated energies each; distribution distance × √n 1.21
   (constant total rate) and 0.43 (constant transition rate), below the test's 1.95 bound (about the
   0.1 % point for independent samples).
2. Published case γ = 1.5, r̄ = 0.02 (285,961 flares): index 1.501, waiting times with standard
   deviation / mean 1.001. **The time-mean energy reads 762**, 22 % above the 625 of Eq. 38, which
   the source writes as an approximation; the TDD gives no tolerance.
3. Calibrated constants, seeds disjoint from the calibration's: 0.980 flares of at least 10³⁴ erg
   per 800 years (5,254 counted, 1.4 standard errors below 1), index 1.801.

Real-data check: over 400 attempts the median 1,000-year maximum is 10^34.29 erg, and every attempt
exceeds both the largest measured solar flare (4.26 × 10³² erg) and the Carrington estimate
(10³² erg): they are common values of the maximum, not its tail.

## The tail (read this)

Generalised Pareto fit above the 99th percentile (u = 35.0346): **accepted** (Anderson–Darling
bootstrap p = 0.48), σ = 0.0495, ξ = −0.284 (shape between −0.40 and −0.28 for thresholds from the
90th to the 99.5th percentile). ξ < 0 gives a largest possible S of about **35.209**.

| b (bits) | 12 | 16 | 17 | 20 | 24 | 32 | 40 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| devnet curve Cal(b) | 35.148 | 35.184 | 35.187 | 35.216 | 35.254 | 35.331 | 35.408 |
| the fit | 35.148 | 35.181 | 35.186 | 35.196 | 35.203 | 35.208 | 35.209 |

**Above about 19 bits the shared linear extrapolation asks for more than the fit's end point.** If
the fit is right, those levels cannot be reached (the FQ-228 problem). The curve was not changed.

Splitting (`pass1_splitting -- SPA-06 20`, N = 200, k = 1, 20 runs per level): at 12 bits 16 of 20
runs die out, and the mean over the 20 reads 10.2 bits; from 16 bits all die out. A likely reason,
**not separately tested**: S is the size of one jump, so a copied replica already carries the whole
jump and the replicas end up with the same score.

## Robustness size (TDD row 33)

The shared default of a shift of the uniforms, ε₀ = 0.05/√12 = 61,992,513 / 2³², keeps no event at
8 bits: the largest flare comes from one uniform close to 1. Halving: 0 % down to ε₀/2⁸, 12 % at
ε₀/2¹⁰, 40 % at ε₀/2¹¹, **63 % at ε₀/2¹² = 15,134 / 2³² (163 of 256)**, the first value in the
50–95 % band, used (`EPS_ROBUST`; AIS-03 landed on the same halving). ε₀/2¹⁴ keeps 88 %, ε₀/2¹⁶
97 %. At this size the test says little more than that the same flare is drawn again.

## Points the TDD leaves open

Fixed here so that every engine computes the same bits; the reviewer confirms or changes each one
(a change regenerates the golden vectors and the calibration).

1. **Draws.** One word per candidate slot from each of substreams 1 (gap), 2 (acceptance) and 3
   (size), whatever happens; gap = 40 × (−ln((w + 1)/2³²)); a candidate is accepted when
   w/2³² < 1 − Ē^(−0.8) (never below Ē = 1).
2. **Constants.** 1 − γ = −0.8 and log₁₀ 2, ln 10 rounded to Q32.32; −1/(γ − 1) = −1.25 exact. The
   size of Eq. 37 is capped at Ē.
3. **Mask.** Candidates after T are drawn and ignored. A run whose 8,192 slots end before T would be
   a Model anomaly (probability negligible at a mean of 2,328).
4. **S.** 30 + log₂(ΔĒ) × log₁₀ 2, floored to Q16.16; 0 when no flare happens. Ties keep the
   earliest flare.
5. **Checkpoint (§3).** At times (k + 1) T/64: index `u8`, Ē at that time, flares so far `u16`
   (saturating), largest log₁₀ energy Q16.16, its time in hours `u32` (1,000 years of 8,766 hours),
   second-largest Q16.16, Ē just before the largest.
6. **Descriptors.** d2 uses the waiting time since the previous flare (or the start), and
   w̄ = T / N.
7. **Validation (1).** The analytic cases use their own rate laws through the same thinning loop;
   the constant-transition-rate case is thinned at the bound 0.8 (energy 80, never reached).

## Tools

```
cargo test --release -p table-spa-06-v1 -- --ignored --nocapture time_unit
swanomaly-conformance table SPA-06 calibrate --attempts 1048576 --out src/calibration.rs && cargo fmt
swanomaly-conformance table SPA-06 golden --count 1000 --out golden/v1.json
swanomaly-conformance table SPA-06 verify golden/v1.json
swanomaly-conformance table SPA-06 robustness --events 256 [--eps-raw N]
swanomaly-conformance table SPA-06 cycles --attempts 1000
node tools/research/pass1-plot.mjs SPA-06
cargo run --release -p swanomaly-amplify --example pass1_splitting -- SPA-06 20
```
