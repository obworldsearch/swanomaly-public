# ml/ (restricted)

Swanomaly models in Python (§14): surprise scoring, early warning, cross-table embedding,
emulators. Private company property: weights stay in the private zone (§14.6). Gate G4.

Brain v1 (ADR 0035): `swanomaly_ml.linear` trains a per-table ridge model of the descriptor from
early-checkpoint features computed in Rust (`swanomaly_catalog::brain::dataset_csv`), with seed-range and
grey-swan splits, a split-conformal 90 % error bound and a model card. Standard library only. The command-line
wrapper that wrote the dataset (`swanomaly-committee brain-dataset`, and `just brain-train` over it) went with the
committee crates (ADR 0139): no command writes the dataset today; the Python side reads any CSV in the format below.

    just test-py lint-py        # runs the tests and linters of this package

`tests/data/parity.json` pins the integer inference shared with Rust; regenerate it with
`python -m swanomaly_ml parity` after changing the inference path.

## Extreme-value statistics (master brief §4 item 2)

`swanomaly_ml.evt` fits, per table and metric, a peaks-over-threshold GPD model and a block-maxima
GEV model, and gives an observed value a return period with a confidence interval. Standard library
only; private servers only, never consensus. Errors and refusals name counts and settings, never
sample values; the dataclasses keep samples out of `repr`.

    python -m swanomaly_ml evt --input samples.csv --column s --threshold-quantile 0.99 \
        --value X --attempts-per-day N [--return-attempts N ...] [--block-size B] [--bootstrap 99]

The input is the `brain-dataset` CSV (`index,s,<features>,<descriptor>`): `s` is decoded from Q32.32,
other columns from Q16.16 (`--scale 1` reads a plain CSV as is). `--value` is in decoded units;
`--value -` reads it from standard input (how a private pipeline can pass an outcome's
S, so it never appears on a command line). A share-archive export
(`index,s,seal_level,level,tail,calibration,…`, ADR 0062) is first filtered to one common calibrated
level L (`--common-level auto|none|<bit units>`): shares sealed at or below L that reached L and
calibration runs that reached L, so the sample is S given S ≥ Cal(L) and probabilities count only
those attempts; the JSON records the filter under `input.level_filter`. The
command prints JSON (parameters, intervals, return period, return levels, optional GEV, diagnostics);
`null` marks an unbounded interval end. Exit status 3 means the GPD fit was refused.

| Step | Method | Source |
|---|---|---|
| GPD likelihood, exponential case for ξ → 0 | maximum likelihood on the excesses over u | Coles (2001), ch. 4 |
| GPD optimiser | one-dimensional profile in θ = ξ/σ, grid scan then golden-section refinement | Grimshaw (1993); Kiefer (1953) |
| Cross-check estimate | probability-weighted moments | Hosking & Wallis (1987) |
| Exceedance rate ζ = k/n | Wilson score interval | Wilson (1927) |
| ξ interval | profile likelihood (σ maximised by Newton steps in log σ) | Coles (2001), ch. 2 and 4 |
| Return period of x, return level for N attempts | joint profile likelihood of P(X > x) = ζ·(1 + ξ(x−u)/σ)^(−1/ξ) over (ζ, σ, ξ), Nelder–Mead inner fits | Coles (2001), ch. 4; Nelder & Mead (1965) |
| Threshold choice | mean residual life and parameter stability (ξ, σ − ξu) over candidate quantiles | Coles (2001), ch. 4 |
| GEV block maxima | maximum likelihood (μ, σ, ξ), Gumbel moment start, profile intervals for ξ, return levels and periods | Coles (2001), ch. 3 |
| Goodness of fit | Anderson–Darling statistic, parametric-bootstrap p-value (refits each replicate) | Anderson & Darling (1954); Choulakian & Stephens (2001); Stute et al. (1993) |
| Shape limits | search ξ ∈ [−1, 2] (unbounded likelihood below −1); accept ξ ∈ [−0.5, 1] by default | Smith (1985) |

Refusals (`Refusal` with a `RefusalReason`): invalid input, fewer than 30 exceedances (20 block maxima),
fewer than 3 distinct excesses or constant data, no finite likelihood maximum, a maximum on the edge of
the search domain or a shape outside the accepted range, and a bootstrap p-value at or below 0.01.
Values at or below the threshold get the empirical frequency with a Wilson interval instead of the tail
model; return levels below the threshold are refused.

Limits: exceedances are treated as independent (true for independent seeds, not for clustered series);
the profile intervals are asymptotic (the coverage test requires 91–99 % for a nominal 95 % with 150
excesses over 200 replications; a pilot run measured 96 %); intervals are clipped to the shape search domain; the GEV attempt and day conversions take a
block as `block_size` consecutive attempts; run time grows linearly with the number of exceedances
(measured in the dev image, 10⁵ samples, 99 bootstrap replicates, one value and one return level, no
diagnostics: 4.6 s for 2 000 exceedances, 20 s for 10 000; each diagnostic quantile adds one more fit).

References (DOIs checked against Crossref, the ISBN against Open Library, 2026-11-24):

- S. Coles, *An Introduction to Statistical Modeling of Extreme Values*, Springer, 2001. ISBN 978-1-85233-459-8, doi:10.1007/978-1-4471-3675-0.
- S. D. Grimshaw, Computing maximum likelihood estimates for the generalized Pareto distribution, *Technometrics* 35(2):185–191, 1993. doi:10.1080/00401706.1993.10485040.
- J. R. M. Hosking, J. R. Wallis, Parameter and quantile estimation for the generalized Pareto distribution, *Technometrics* 29(3):339–349, 1987. doi:10.1080/00401706.1987.10488243.
- R. L. Smith, Maximum likelihood estimation in a class of nonregular cases, *Biometrika* 72(1):67–90, 1985. doi:10.1093/biomet/72.1.67.
- J. A. Nelder, R. Mead, A simplex method for function minimization, *The Computer Journal* 7(4):308–313, 1965. doi:10.1093/comjnl/7.4.308.
- J. Kiefer, Sequential minimax search for a maximum, *Proc. Amer. Math. Soc.* 4(3):502–506, 1953. doi:10.1090/S0002-9939-1953-0055639-3.
- E. B. Wilson, Probable inference, the law of succession, and statistical inference, *JASA* 22(158):209–212, 1927. doi:10.1080/01621459.1927.10502953.
- T. W. Anderson, D. A. Darling, A test of goodness of fit, *JASA* 49(268):765–769, 1954. doi:10.1080/01621459.1954.10501232.
- V. Choulakian, M. A. Stephens, Goodness-of-fit tests for the generalized Pareto distribution, *Technometrics* 43(4):478–484, 2001. doi:10.1198/00401700152672573.
- W. Stute, W. Gonzáles Manteiga, M. Presedo Quindimil, Bootstrap based goodness-of-fit-tests, *Metrika* 40(1):243–256, 1993. doi:10.1007/BF02613687.
