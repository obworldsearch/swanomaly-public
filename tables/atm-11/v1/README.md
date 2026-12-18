# ATM-11 v1 — Lorenz-96 extremes (reference simulator)

This crate implements the Table Design Document of Appendix C of the specification. Every value
in that TDD is a proposal until a human domain reviewer (atmospheric dynamics), a safety
reviewer and the founder's delegate sign the `[review]` section of `manifest.toml` (§0, §9.10,
C.12). Until then ATM-11 runs on devnet only.

## Status

| Item | State |
| --- | --- |
| Reference simulator (C.2–C.8) | done, `src/lib.rs` |
| Golden vectors (C.12) | 1,000 vectors in `golden/v1.json`, generated before review |
| Calibration | devnet only: 262,144 direct attempts, measured to about 15 bits, extrapolated to 40 bits (`src/calibration.rs`) |
| Calibration for testnet/mainnet | to do: 10⁸ attempts plus adaptive multilevel splitting (§9.7), Private Compute Cluster |
| zkVM cycle count (C.9) | not measured; ZK is off at launch (ADR 0017, Q-07) |
| Sign-offs | **none** |

## Points the TDD leaves open

The reference fixes each point below so that every engine computes the same bits. The domain
reviewer must confirm each one or change it. Any change regenerates the golden vectors and the
calibration before activation.

1. **Where the |X| bound applies (C.8).** The bound of 64 is applied once per step, after the
   noise is added, to every site. Runge–Kutta stages are not bounded. Debug builds assert
   |X| < 64; release builds saturate.
2. **Box–Muller pairing (C.4).** Pair j (0 to 19) gives ξ_a to site 2j and ξ_b to site 2j + 1,
   one pair after another, at every step.
3. **Initial-condition draw (C.2).** v_k comes from `swanomaly-prng` `uniform_symmetric`: one 32-bit
   word w per site, v_k = (w − 2³¹) / 2³¹, so v_k is in [−1, 1).
4. **Products and floors (C.8).** Every Q32.32 product widens to i128 and floors on the shift.
   Local energy is e = floor(X ⊗ X / 2) (arithmetic shift). Window means are floor(sum / 16).
5. **Window start (C.5).** Windows fill from step 0, spin-up included, so the first full window
   that excludes the spin-up ends at step 271, the first step that enters S.
6. **Ties (C.5, C.6).** The argmax site at a step is the lowest index among equal means. A new
   maximum of S needs a strictly larger value, so the earliest peak wins.
7. **Checkpoint fields (C.3).** The step index is the 0-based index of the last step in the
   block of 32 (31, 63, …, 2,047). The running maximum is 0 before step 271.
8. **Precursor (descriptor 8).** "Total energy" is Σ_k e_k at a step. The mean covers the 128
   steps before n\*, excluding n\*, and fewer if fewer exist. When n\* is within 128 steps of the
   spin-up end, those steps include spin-up steps; the TDD says the spin-up is excluded from
   descriptors, so the reviewer should say whether the window should start at step 256 instead.
9. **Drift (descriptor 7).** The argmax site of each step is the site of the largest windowed
   energy at that step (not the site of the running maximum). The value is the sum of the 64
   signed steps ending at n\* (each wrapped to [−20, 19]) divided by 64 × K/2, which is the
   mean step divided by K/2. The same spin-up question as point 8 applies.
10. **Persistence, extent, recovery (descriptors 5, 6, 10).** Persistence counts consecutive
    steps after n\* with 5ē_{k\*} ≥ 4S (that is ē ≥ 0.8 S in integers). Extent counts sites with
    2ē_k ≥ S, k\* included. Recovery counts steps after n\* while ē_{k\*} ≥ μ_e, where μ_e is the
    mean windowed local energy from calibration. Trackers still open at the end keep their
    count (C.6).
11. **Sharpness (descriptor 9).** max over k of |X_{k+1} − X_k| at n\*, after noise and bound,
    wrapping k = 39 to site 0.
12. **Robustness signs (C.7).** Variant j reads one 32-bit word per site from substream 16 + j;
    bit 0 set adds EPS_ROBUST, clear subtracts it. The perturbation is applied after the
    initial-condition draw and before step 0.
13. **Descriptor constants (C.6).** μ_S, s_S, μ_tot, s_tot and μ_e come from the devnet
    calibration (`src/calibration.rs`). s_tot is the standard deviation of the per-attempt mean
    total energy. The §9.7 campaign replaces them.
14. **Calibration measure.** The devnet campaign measured μ_S ≈ 73.9, s_S ≈ 6.5 and mean total
    energy ≈ 374.9 (about 9.4 per site), close to published Lorenz-96 values for F = 8. The
    reviewer should confirm that S, as defined, is the extreme statistic the TDD intends.

## Tools

```
swanomaly-conformance golden --count 1000 --out golden/v1.json
swanomaly-conformance verify golden/v1.json
swanomaly-conformance calibrate --attempts 262144 --out src/calibration.rs
swanomaly-conformance engine --rarity-bits 524288 --count 1000   # b = 8 bits
swanomaly-miner self-test
swanomaly-miner benchmark --table 1011 --seconds 10
```
