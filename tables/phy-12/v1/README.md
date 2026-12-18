# PHY-12 v1 — Dimuon bump search (CERN open data)

Reference simulator of `docs/tdd/PHY-12-v1.md` (signed by the founder on 2026-12-02). Safety class P. **A toy Poisson
spectrum: not a particle search, not a physics result, not a discovery.** Neither CERN nor the experiments endorse it
(CERN Open Data Policy); every public text must say so.

## What it is

300 independent Poisson counts for 10 MeV bins between 2.0 and 5.0 GeV; the means are frozen (`src/constants.rs`) and come from
one fit to the 2,000 events of CMS open data record 301 (`dimuon-Jpsi.csv`, CC0, kept outside the repository). The statistic S is the
largest local significance of an excess over the expected counts, over every window of 3 to 20 bins: the look-elsewhere effect of
a spectrum of this size.

## Regenerating the constants

```
node tables/phy-12/gen-constants.cjs <directory holding dimuon-Jpsi.csv> > tables/phy-12/v1/src/constants.rs
```

Fit (σ fixed at 50 MeV, background integrated over each bin, exact normal CDF): a = 2.83104, b = −0.83884 per GeV, N_1 = 129.753,
N_2 = 11.315; deviance 328.55 on 296 degrees of freedom (many bins are nearly empty: a guide only); psi(2S) improves −2 ln L by
1.27, so it is a published resonance kept in the model, not a finding. The largest mean is 17.1 (the J/psi bin), the smallest 1.4.

## Conventions fixed here (the TDD left them open)

1. Poisson by inversion of the cumulative law from `P(0) = e^-μ` (Q0.64) and `p_{k+1} = p_k μ / (k + 1)`, at most 40 terms.
2. Windows are evaluated at the bin that closes them; the maximum is over all of them; ties: narrowest window, then lowest mass.
3. The scan compares `D = Z²`; one square root at the end; S is truncated to Q16.16.
4. Checkpoints: one per 5 bins (47 bytes, slots 0 … 59); slots 60 … 63 repeat the final state.
5. Descriptor 4 (windows above 3 sigma) is capped at 250.
6. Robustness: every word of substream 1 is shifted by ε times an independent uniform (substream 16 + j), modulo 1.

## Results (devnet, 2026-12-02)

| Check | Result |
| --- | --- |
| Golden vectors | 1,000 of 1,000 bit for bit |
| Incremental scan against a direct search over all 5,000 windows | identical (8 attempts, S, position, width, count of Z > 3) |
| Poisson law (200,000 draws, bins of mean 5 and 17) | mean and variance within the test tolerances |
| Clone / resume (complete state, AI plan stage 1) | bit-identical for every cut tried |
| Float scan (disassembly) | pass, no floating-point instruction |
| S over 4,096 attempts | mean 3.04 sigma, median 3.00, 99th percentile 4.25, maximum 5.07 |
| Calibration (2^20 attempts) | 43 s, curve of 257 levels, commitment 330767492f53…7112 |
| Cost | 8.3 × 10⁵ cycles (mean of 2,000 attempts, 414 µs at 1,996 MHz): class S; ADR 0118 offset about 3.6 bits |
| Robustness first pass | 6 of 128 events at 8 bits persist, with the **provisional** ε (0.0144 of a uniform) |

Robustness reading: with that ε a variant changes about 28 of 300 counts (9 %) and moves S by up to ±0.5 sigma (10 % and 90 %
quantiles), which is more than the gap between Cal(8) and Cal(6). Poisson counts jump when a word crosses a cumulative boundary, so a
shift of the size that suits continuous tables is large here. ε was **not** reduced to pass: the shared ε procedure (FQ-266) must
run first and be applied to every table the same way.

## Limits

A toy: independent bins, a smooth exponential, two Gaussian peaks, no detector, acceptance or systematic effects; 2,000 events fix
the background only roughly (record 5201 or 700 would give a better one: a v2, another download, founder's decision).
