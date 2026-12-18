"""Majority-attack study (docs/analysis/majority-attack-study-protocol-2026-12-16.md). Pure Python, deterministic seeds, no dependency.

A private chain (attacker share q) races the honest chain (1 - q) from a common fork point; each chain keeps its own ASERT difficulty
and the stall relief of ADR 0151 (the model of tools/sim/asert_half_life.py). Cumulative work = sum of 2^L of the blocks.
Success for k confirmations: at some event at or after the honest chain's k-th block, the private chain is strictly heavier.
Horizon: the honest chain reaches 720 blocks (the deep-reorganisation guard).
Run:  python -u -I tools/sim/majority_attack.py
"""
import math
import random

T = 120.0
GRACE = 600.0
STEP = 60.0
TAU = 1200.0
H0 = 1.0e6
L_EQ = math.log2(H0 * T)
HORIZON_BLOCKS = 720
KS = [1, 6, 10, 30, 60, 100]
QS = [0.10, 0.20, 0.30, 0.40, 0.45]
TRIALS = 1000


class Chain:
    """One chain's block production under its own hash power (multiple of H0)."""

    def __init__(self, mult, rng):
        self.mult, self.rng = mult, rng
        self.parent = 0.0
        self.l0 = L_EQ
        self.height = 0
        self.work = 0.0
        self.next_time = None
        self._draw(0.0)

    def _draw(self, t):
        """Time and difficulty level of the next block, from time t (the parent's time or later), with relief."""
        e = -math.log(1.0 - self.rng.random())
        while True:
            g = t - self.parent + 1e-6
            if g >= GRACE:
                k = math.floor((g - GRACE) / STEP)
                excess = k * STEP
                boundary = self.parent + GRACE + (k + 1) * STEP
            else:
                excess = 0.0
                boundary = self.parent + GRACE
            lvl = self.l0 - excess / TAU
            rate = H0 * self.mult / 2.0 ** lvl
            dt = boundary - t
            if rate * dt >= e:
                self.next_time = t + e / rate
                self.next_level = lvl
                return
            e -= rate * dt
            t = boundary

    def advance(self):
        """Take the pending block; returns its time."""
        t = self.next_time
        self.work += 2.0 ** self.next_level
        self.l0 += (T - (t - self.parent)) / TAU
        self.parent = t
        self.height += 1
        self._draw(t)
        return t


def trial(q, rng_h, rng_a):
    h, a = Chain(1.0 - q, rng_h), Chain(q, rng_a)
    last_lead = -1.0
    t_k = {}
    while h.height < HORIZON_BLOCKS:
        if h.next_time <= a.next_time:
            t = h.advance()
            if h.height in KS:
                t_k[h.height] = t
        else:
            t = a.advance()
        if a.work > h.work:
            last_lead = t
    return {k: last_lead >= t_k[k] for k in KS}, t_k


def nakamoto(q, k):
    if q >= 0.5:
        return 1.0
    p = 1.0 - q
    lam = k * q / p
    s = 0.0
    for n in range(k + 1):
        poisson = math.exp(-lam) * lam ** n / math.factorial(n)
        s += poisson * (1.0 - (q / p) ** (k - n))
    return 1.0 - s


def wilson(x, n, z=1.96):
    p = x / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    w = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return max(0.0, c - w), min(1.0, c + w)


def main():
    print("closed form (constant difficulty): P(success) by q (rows) and k confirmations (columns)")
    print("q     " + "".join(f"k={k:<9}" for k in KS))
    for q in QS:
        print(f"{q:.2f}  " + "".join(f"{nakamoto(q, k):<11.5f}" for k in KS))
    print()
    print(f"simulation, ASERT tau {TAU:.0f} s with relief, {TRIALS} trials per q, horizon {HORIZON_BLOCKS} honest blocks")
    for q in QS:
        wins = {k: 0 for k in KS}
        times = {k: [] for k in KS}
        for i in range(TRIALS):
            res, t_k = trial(q, random.Random(16000 + i), random.Random(916000 + i))
            for k in KS:
                wins[k] += res[k]
                times[k].append(t_k[k])
        print(f"q={q:.2f}")
        for k in KS:
            lo, hi = wilson(wins[k], TRIALS)
            ts = sorted(times[k])
            print(f"  k={k:<4} sim {wins[k] / TRIALS:.4f} [{lo:.4f}, {hi:.4f}]  closed {nakamoto(q, k):.4f}  median time to k blocks {ts[len(ts) // 2] / 60:.1f} min (ideal {k * T / 60:.1f})")
    print("DONE")


if __name__ == "__main__":
    import sys

    if len(sys.argv) > 1 and sys.argv[1] == "control":
        # Control added after the first run (not in the protocol): constant difficulty (no adaptation, no relief), to separate the
        # effect of ASERT and the relief from the tie rule and the approximation of the closed form.
        TAU = 1.0e12
        GRACE = 1.0e18
        print("CONTROL: constant difficulty, no relief")
    main()
