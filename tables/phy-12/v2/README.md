# PHY-12 v2: dimuon bump search (CERN open data record 5201)

Reference simulator of `docs/tdd/PHY-12-v2.md`. It replaces v1 (`tables/phy-12/v1`, record 301, kept and inactive) under the written rule
`docs/tdd/PHY-12-v2-selection-rule-2026-12-02.md`, which it meets. Safety class P. **A toy Poisson spectrum: not a particle search, not a physics
result, not a discovery.** Neither CERN nor the experiments endorse it (CERN Open Data Policy).

## Regenerating the constants

```
node tables/phy-12/gen-constants-v2.cjs <directory holding Dimuon_DoubleMu.csv> > tables/phy-12/v2/src/constants.rs
```

Takes about 15 minutes (three background degrees, then the v1-form comparison). The CSV (13,935,840 bytes, adler32 5b87a72a) stays outside the repository.

## What changed from v1

| | v1 | v2 |
| --- | --- | --- |
| Data | record 301, 2,000 events | record 5201, 14,846 events in the window |
| σ | fixed 50 MeV (founder, free fit 51.5) | fitted 32.14 MeV (inside the published 20 to 50) |
| Means | 1.4 to 17.1 | 7.7 to 852.1 |
| Poisson sampler | inversion from P(0), at most 40 terms | inversion walking from the mode (frozen mode probability and cumulative value), exact at any mean |
| Deviance per degree of freedom on its own data | 328.55 / 296 = 1.11 | 611.99 / 295 = 2.07 (the v1 form on these data: 1,815.31 / 296 = 6.13) |

The v1 number is lower because 2,000 events leave most bins with few counts, where the deviance is only a guide; on the larger sample the comparison that
counts is the last row: the v2 model fits the same data three times better than the v1 form.

## Results (devnet, 2026-12-02)

| Check | Result |
| --- | --- |
| Tests | 10 pass, 2 research tests ignored; includes the Poisson law at means 7.7, medium and 852 (mean and variance within five standard errors), the **exact inversion against the cumulative law** step by step, the incremental scan equal to a direct search over all 5,000 windows, clone/resume bit-identical |
| Golden vectors | 1,000 of 1,000 bit for bit (`golden/v2.json`) |
| Float scan, clippy (pedantic), fmt | pass |
| S over 4,096 attempts | mean 3.05 sigma, median 3.01, 99th percentile 4.31, maximum 5.13 (v1: 3.04, 3.00, 4.25, 5.07) |
| Calibration (2^20 attempts) | 55 s, 257 levels, commitment a1eaee18df144fbf17fd5f96c7a4aa71fcc27d9323e8b12fe791d63b4188e505 |
| Robustness first pass | 16 of 128 events at 8 bits persist (12 %), with the **provisional** ε; a variant changes 58 of 300 counts (19 %) and moves S by up to ±0.55 sigma (10 % and 90 % quantiles) |
| Cost | 8.33 × 10⁵ cycles (mean of 2,000 attempts on the quiet machine, 417 µs at 1,996 MHz; p95 1.04 × 10⁶): class S; v1 on the same run 8.13 × 10⁵; ADR 0118 offset 3.585 bits (57.4 sixteenths) |

As for v1, ε was **not** changed to pass: the shared ε procedure (FQ-266) runs first, for every table the same way.

## Limits

See TDD §5 and §8: the fit is better, not perfect (a cubic background term would improve −2 ln L by 106.8, which the written degree rule does not select);
educational selection; no detector effects.
