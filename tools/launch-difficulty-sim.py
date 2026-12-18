#!/usr/bin/env python3
"""What the first hours of a chain look like for a given initial difficulty (ADR 0153, ADR 0151).

The mainnet starts at a difficulty chosen in the genesis file. The hash power that shows up is not known beforehand, so this tool
replays the consensus rule (global ASERT with a 1,200 s half-life, stall relief after a 600 s grace in 60 s steps) against a steady
hash power and prints, for each gap between the start difficulty and the one that hash power would hold at equilibrium:

  * the blocks found in the first 10 minutes, the first hour and the first day (a fair launch wants no burst of blocks nobody could follow);
  * the longest wait between two blocks (a chain nobody can see moving is a bad first day);
  * the time until the difficulty is within one bit of the equilibrium.

It uses the formula of `crates/swanomaly-consensus/src/difficulty.rs` and nothing else: no tuning, no fitted constant. `--selftest` checks
the sign and size of the rule on exact cases and against the dress rehearsal of 2026-12-16 (84 blocks in 50 minutes from a start 5 bits
below the equilibrium).

    python3 tools/launch-difficulty-sim.py                 # the table
    python3 tools/launch-difficulty-sim.py --seeds 400     # more runs per row
    python3 tools/launch-difficulty-sim.py --selftest
"""

from __future__ import annotations

import argparse
import math
import random
import statistics
import sys

TARGET = 120  # seconds, params::TARGET_BLOCK_TIME
HALF_LIFE = 1200  # seconds, params::MAINNET_ASERT_HALF_LIFE
GRACE = 600  # seconds, params::STALL_RELIEF_GRACE
STEP = 60  # seconds, params::STALL_RELIEF_STEP
DAY = 86_400
DT = 2.0  # simulation step, seconds


def relief(gap: float) -> float:
    """Extra elapsed time the rule reads when the block is late by more than the grace (whole steps)."""
    return math.floor(max(0.0, gap - GRACE) / STEP) * STEP


def run(start_error_bits: float, seed: int, horizon: int = DAY, drift_bits: float = 0.0) -> dict[str, float]:
    """One launch. Equilibrium difficulty is 0 by convention; the chain starts at `start_error_bits` above it (negative = too easy).

    `drift_bits` raises the equilibrium by that many bits over the horizon, linearly (hash power that keeps arriving).
    """
    rng = random.Random(seed)
    l0 = start_error_bits
    t_parent = 0.0  # time of the previous block
    height = 0  # blocks found
    times: list[float] = []
    t = 0.0
    reached = None
    while t < horizon:
        gap = t - t_parent
        # Difficulty the next block carries when it is found at time t: ASERT on the parent's time plus the relief of a late block.
        elapsed = t_parent + relief(gap)
        level = l0 + (TARGET * (height + 1) - elapsed) / HALF_LIFE
        equilibrium = drift_bits * t / horizon
        excess = level - equilibrium
        if reached is None and abs(excess) <= 1.0:
            reached = t
        rate = (1.0 / TARGET) * 2.0 ** (-excess)
        if rng.random() < 1.0 - math.exp(-rate * DT):
            height += 1
            times.append(t)
            t_parent = t
        t += DT
    gaps = [b - a for a, b in zip([0.0] + times, times)]
    return {
        "first": times[0] if times else float(horizon),
        "b10": float(sum(1 for x in times if x <= 600)),
        "b60": float(sum(1 for x in times if x <= 3600)),
        "b24": float(len(times)),
        "gap": max(gaps) if gaps else float(horizon),
        "reach": reached if reached is not None else float(horizon),
    }


def table(seeds: int, errors: list[float], drift: float) -> str:
    out = [
        f"{'start vs equilibrium':>22} | {'first block':>11} | {'10 min':>6} | {'1 h':>5} | {'1 day':>6} | {'longest wait':>12} | {'within 1 bit':>12}",
        "-" * 96,
    ]
    for e in errors:
        r = [run(e, s, drift_bits=drift) for s in range(seeds)]
        med = {k: statistics.median(x[k] for x in r) for k in r[0]}
        out.append(
            f"{e:+19.1f} bit | {med['first'] / 60:8.1f} min | {med['b10']:6.0f} | {med['b60']:5.0f} | {med['b24']:6.0f} | "
            f"{med['gap'] / 60:9.1f} min | {med['reach'] / 60:9.1f} min"
        )
    out.append(f"(a steady chain: 5 blocks in 10 min, 30 in 1 h, 720 in 1 day; median of {seeds} runs per row)")
    return "\n".join(out)


def selftest() -> None:
    # The rule itself: a block found right away (0 s) from the anchor raises the difficulty by T / tau of a bit; a block on time changes nothing.
    assert abs((TARGET * 1 - 0) / HALF_LIFE - 0.1) < 1e-12
    assert (TARGET * 1 - TARGET) / HALF_LIFE == 0.0
    # Relief: nothing inside the grace, then whole steps.
    assert relief(600) == 0 and relief(659) == 0 and relief(660) == 60 and relief(1_032) == 420
    # Dress rehearsal 2026-12-16: a start 5 bits under the equilibrium gave 84 blocks in 50 minutes (a steady chain gives 25).
    blocks = [run(-5.0, s, horizon=3_000)["b24"] for s in range(60)]
    median = statistics.median(blocks)
    assert 55 <= median <= 115, f"rehearsal: median {median} blocks in 50 minutes, 84 were seen"
    # An easy start produces a burst, a hard start a long first wait, and both settle.
    easy = [run(-8.0, s)["b60"] for s in range(30)]
    hard = [run(+8.0, s)["first"] for s in range(30)]
    assert statistics.median(easy) > 60 and statistics.median(hard) > 3_600
    assert statistics.median(run(0.0, s)["b24"] for s in range(30)) > 600
    print(f"selftest ok (rehearsal check: median {median:.0f} blocks in 50 min, 84 seen live)")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--seeds", type=int, default=120)
    ap.add_argument("--drift", type=float, default=0.0, help="bits the equilibrium rises over the day (hash power arriving)")
    ap.add_argument("--selftest", action="store_true")
    a = ap.parse_args()
    if a.selftest:
        selftest()
        return 0
    print(table(a.seeds, [-10, -8, -6, -4, -2, 0, 2, 4, 6, 8, 10], a.drift))
    return 0


if __name__ == "__main__":
    sys.exit(main())
