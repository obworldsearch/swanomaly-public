# FIN-01 v2 — Market crash (reference simulator)

**Safety class P**: a stylised synthetic index with two aggregate trader groups; no real market, instrument, exchange or institution; no strategy is optimised or reported.

Implements `docs/tdd/FIN-01-v1.md` (valid v1, signed by delegation, ADR 0055, conditions lifted by ADR 0072): the DCA-HPM structural stochastic volatility model
of Franke & Westerhoff (2012), working-paper Table 1 values. Built 2026-12-01 on the founder's accord (ADR 0119) as the tenth place of the launch set. Devnet only.

## Status (nothing below is claimed before it ran)

| Item | State |
| --- | --- |
| Reference simulator | done; 5 unit tests pass (logistic share, determinism, robustness, clone at nine cut days, resume) |
| Stylised facts (TDD §12 validation 1) | first look (2,048 windows): mean absolute daily return 0.751 % against 0.713 % for the S&P 500 1980–2007; the other moments of Table A1 are not yet compared |
| s_D (row 26) | **v2: 9.18 %** (raw 39,440,118,511, 2026-12-16): standard deviation of the largest peak-to-trough fall over 2,048 attempts (mean 18.29 %), frozen in `lib.rs`; v1: 9.21 % (mean 18.26 %) |
| Golden vectors, calibration of the curve, cost | not yet run (full machine, after the AI Pilot measurement) |
| Clonable state (AI plan, stage 1) | `State`; `resume` redraws the noises of the days still to come (the fresh streams advanced to the same day); a resume at day 0 is the attempt of the fresh seed |
| Robustness epsilon (row 25) | provisional 0.05/sqrt(12) |

## Conventions fixed here

1. Normals: day t uses the pair t / 2 of the engines' Box–Muller on each substream, its first normal for even t and its second for odd t.
2. Order of day t: price from the previous demands and shares; share from the previous attractiveness; attractiveness; then the demands with the noises of day t.
   Day 0: p_0 = p_{-1} = p* = 0, a_{-1} = alpha_0.
3. The logistic argument is clamped to ±20 (the TDD says ±40; e^40 does not fit Q32.32).
4. Recovery = the first day after the crash day with p at or above the pre-crash level; 256 if never in the window.
5. S can in principle be negative if no return in the window is negative; it was positive in every attempt tried.

## Results of 2026-12-02 (devnet, the machine of the founder; these supersede the "not yet run" rows above)

| Item | Result |
| --- | --- |
| Calibration | 2^20 attempts in 25 s, curve of 257 levels, commitment eabe2229…1a6b |
| Golden vectors | 1,000 in `golden/v1.json`, **1000/1000 match bit for bit** |
| Robustness (first pass, provisional eps) | **1 of 128** events at b = 8 bits persist (0 %): shifting the uniforms behind both noises by the provisional eps changes which day is the worst day and its depth; the market state amplifies the shift (the regime switching). Reported as measured; the shared eps procedure has not run, and the TDD §7.1 sensitivity check is not run |
| Cost | 304 µs mean, 351 µs p95 per attempt: 6.08e5 cycles mean: class S |
| Work offset (ADR 0118) | log2(10^7 / 6.08e5) = 4.04 bits → 4.0625 |

## v2 build status (2026-12-16)

TDD `docs/tdd/FIN-01-v2.md` signed by the founder on 2026-12-16 (ADR 0152). Written: the scale-mixture noises (p = 0.02 as a threshold on a 32-bit word, k = 3, rescaling 1/sqrt(1.16) in Q32.32; draw order in convention 6 of `src/lib.rs`).
Not done: tests of the mixture, golden vectors (Linux and Windows), engines, the 10^6 calibration pass (`calibration.rs` is now v2's curve (1,048,576 attempts, 2026-12-16, commitment 5d657169…7385)), class and work offset, robustness, registry entry, the real-data comparison, node and genesis wiring. v1 stays in the launch set.

Robustness (2026-12-16, `docs/analysis/v2-robustness-2026-12-16.md`): 89 of 128 events persist at the constant already in the crate; inside the 50-95 % band, no change.

Windows (2026-12-16, `docs/analysis/v2-windows-verification-2026-12-16.md`): reference simulator and the portable and AVX2 CPU engines 1000/1000 on the founder's laptop. Any change of `calibration.rs` requires regenerating the golden file.
