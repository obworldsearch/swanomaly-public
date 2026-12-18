# FIN-01 v1 — Market crash (reference simulator)

**Safety class P**: a stylised synthetic index with two aggregate trader groups; no real market, instrument, exchange or institution; no strategy is optimised or reported.

Implements `docs/tdd/FIN-01-v1.md` (valid v1, signed by delegation, ADR 0055, conditions lifted by ADR 0072): the DCA-HPM structural stochastic volatility model
of Franke & Westerhoff (2012), working-paper Table 1 values. Built 2026-12-01 on the founder's accord (ADR 0119) as the tenth place of the launch set. Devnet only.

## Status (nothing below is claimed before it ran)

| Item | State |
| --- | --- |
| Reference simulator | done; 5 unit tests pass (logistic share, determinism, robustness, clone at nine cut days, resume) |
| Stylised facts (TDD §12 validation 1) | first look (2,048 windows): mean absolute daily return 0.751 % against 0.713 % for the S&P 500 1980–2007; the other moments of Table A1 are not yet compared |
| s_D (row 26) | 9.21 %: standard deviation of the largest peak-to-trough fall over 2,048 attempts (mean 18.26 %), frozen in `lib.rs` |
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
