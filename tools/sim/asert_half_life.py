"""ASERT half-life study for the mainnet (runbook D6). Pure Python, deterministic seeds, no dependency.

Model (the consensus rules of crates/swanomaly-consensus/src/difficulty.rs, reduced to the global difficulty L in bits):
  - block h is found at the first event of a Poisson process of rate H(t) / 2^L(t), H in "attempts per second" (equal cost per attempt);
  - L of block h at its parent's timestamp p:  L0 = L_a + (T*(h-a) - (p - p_a)) / tau, so one block moves L by (T - gap) / tau bits;
  - stall relief (ADR 0151): once the wait since the parent passes GRACE, L falls by one half-life-bit per tau seconds in steps of STEP;
  - the table split, work offsets and the calibration ceiling are not modelled (a ceiling equal to the curve end is ADR 0150 point 4).
Run:  python -I tools/sim/asert_half_life.py
"""
import math
import random
import statistics
import sys

T = 120.0  # target block time, s
GRACE = 600.0
STEP = 60.0
H0 = 1.0e6  # equilibrium attempts per second (only ratios matter)
L_EQ = math.log2(H0 * T)


def simulate(pieces, duration, tau, relief, rng):
    """pieces: [(t_start, multiple of H0)] sorted. Returns the list of block timestamps."""
    times = []
    t = 0.0
    parent = 0.0
    l0 = L_EQ  # difficulty of the next block at its parent's timestamp, without relief
    idx = 0
    while t < duration:
        e = -math.log(1.0 - rng.random())  # hazard to consume
        found = None
        while found is None:
            while idx + 1 < len(pieces) and pieces[idx + 1][0] <= t + 1e-9:
                idx += 1
            h_mult = pieces[idx][1]
            h_end = pieces[idx + 1][0] if idx + 1 < len(pieces) else float("inf")
            g = t - parent + 1e-6  # the epsilon keeps a step boundary from being re-read as the step before it (float rounding)
            if relief and g >= GRACE:
                excess = math.floor((g - GRACE) / STEP) * STEP
                next_boundary = parent + GRACE + (math.floor((g - GRACE) / STEP) + 1) * STEP
            else:
                excess = 0.0
                next_boundary = parent + GRACE if relief else float("inf")
            seg_end = min(next_boundary, h_end, duration + 1e6)
            lvl = l0 - excess / tau
            rate = H0 * h_mult / 2.0 ** lvl
            dt = seg_end - t
            if rate > 0 and rate * dt >= e:
                found = t + e / rate
            else:
                e -= rate * dt
                t = seg_end
                if t >= duration + 1e5:
                    return times
        gap = found - parent
        times.append(found)
        l0 += (T - gap) / tau
        parent = found
        t = found
    return times


def gaps_of(times):
    g, prev = [], 0.0
    for x in times:
        g.append(x - prev)
        prev = x
    return g


def pct(xs, p):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(p * len(xs)))] if xs else float("nan")


def steady(tau, relief, runs, rng):
    days = 7
    out = {"mean": [], "p99": [], "max": [], "stall": []}
    for _ in range(runs):
        times = simulate([(0, 1.0)], days * 86400, tau, relief, rng)
        g = gaps_of(times)
        out["mean"].append(statistics.mean(g))
        out["p99"].append(pct(g, 0.99))
        out["max"].append(max(g))
        out["stall"].append(100.0 * sum(max(0.0, x - 600) for x in g) / (days * 86400))
    return {k: statistics.median(v) for k, v in out.items()}


def drop(tau, relief, factor, runs, rng):
    ev, end = 2 * 86400.0, 4 * 86400.0
    rec, mx, miss = [], [], []
    for _ in range(runs):
        times = simulate([(0, 1.0), (ev, factor)], end, tau, relief, rng)
        after = [x for x in times if x >= ev]
        g = gaps_of(times)
        gaps_after = [x for x, tt in zip(g, times) if tt >= ev]
        r = None
        for i in range(9, len(after)):
            if statistics.mean(gaps_after[i - 9: i + 1]) <= 1.5 * T:
                r = after[i] - ev
                break
        rec.append(r if r is not None else end - ev)
        mx.append(max(gaps_after) if gaps_after else end - ev)
        miss.append(max(0.0, (6 * 3600) / T - sum(1 for x in after if x < ev + 6 * 3600)))
    return {"recover_h": statistics.median(rec) / 3600, "recover_p95_h": pct(rec, 0.95) / 3600,
            "max_gap_min": statistics.median(mx) / 60, "max_gap_p95_min": pct(mx, 0.95) / 60, "missing_in_6h": statistics.median(miss)}


def spike(tau, relief, factor, runs, rng):
    ev, off, end = 86400.0, 86400.0 + 12 * 3600, 86400.0 * 3
    b1, mx_after = [], []
    for _ in range(runs):
        times = simulate([(0, 1.0), (ev, factor), (off, 1.0)], end, tau, relief, rng)
        b1.append(sum(1 for x in times if ev <= x < ev + 3600))
        g = gaps_of(times)
        mx_after.append(max((x for x, tt in zip(g, times) if tt >= off), default=0.0))
    return {"blocks_first_hour": statistics.median(b1), "max_gap_after_leaving_min": statistics.median(mx_after) / 60,
            "max_gap_after_leaving_p95_min": pct(mx_after, 0.95) / 60}


def hopping(tau, relief, factor, runs, rng):
    days = 6
    pieces = [(0, 1.0)]
    for d in range(1, days):
        pieces += [(d * 86400.0, factor), (d * 86400.0 + 4 * 3600, 1.0)]
    st, mx = [], []
    for _ in range(runs):
        times = simulate(pieces, days * 86400, tau, relief, rng)
        g = gaps_of(times)
        st.append(100.0 * sum(max(0.0, x - 600) for x in g) / (days * 86400))
        mx.append(max(g))
    return {"stall_pct": statistics.median(st), "max_gap_min": statistics.median(mx) / 60, "max_gap_p95_min": pct(mx, 0.95) / 60}


def main():
    runs = int(sys.argv[1]) if len(sys.argv) > 1 else 60
    only = sys.argv[2] if len(sys.argv) > 2 else "both"
    taus = [600, 1200, 1800, 3600, 7200]
    print("# raw output of tools/sim/asert_half_life.py (runs per cell: %d, seeds fixed)" % runs)
    for relief in (True, False):
        if only != "both" and (only == "on") != relief:
            continue
        print("\n## relief", "ON" if relief else "OFF")
        print("\n### steady hashrate, 7 days (medians over runs)")
        print("| tau s | mean gap s | p99 gap s | max gap s | time in wait beyond 10 min, % |\n| --- | --- | --- | --- | --- |")
        for tau in taus:
            r = steady(tau, relief, runs, random.Random(1000 + tau))
            print("| %d | %.1f | %.0f | %.0f | %.2f |" % (tau, r["mean"], r["p99"], r["max"], r["stall"]))
        for f in (0.3, 0.1, 0.03, 0.01):
            print("\n### hashrate drops to %g of normal (after 2 days, then stays)" % f)
            print("| tau s | median recovery h | p95 recovery h | median longest gap min | p95 longest gap min | blocks missing in 6 h |\n| --- | --- | --- | --- | --- | --- |")
            for tau in taus:
                r = drop(tau, relief, f, runs, random.Random(2000 + tau))
                print("| %d | %.2f | %.2f | %.0f | %.0f | %.0f |" % (tau, r["recover_h"], r["recover_p95_h"], r["max_gap_min"], r["max_gap_p95_min"], r["missing_in_6h"]))
        for f in (10, 30):
            print("\n### a miner multiplies the hashrate by %d for 12 hours, then leaves" % f)
            print("| tau s | blocks in the first hour (normal 30) | median longest gap after leaving, min | p95 |\n| --- | --- | --- | --- |")
            for tau in taus:
                r = spike(tau, relief, f, runs, random.Random(3000 + tau))
                print("| %d | %.0f | %.0f | %.0f |" % (tau, r["blocks_first_hour"], r["max_gap_after_leaving_min"], r["max_gap_after_leaving_p95_min"]))
        for f in (5, 10):
            print("\n### a miner at %dx hops in for 4 hours every day, then leaves (6 days)" % f)
            print("| tau s | time in wait beyond 10 min, % | median longest gap min | p95 |\n| --- | --- | --- | --- |")
            for tau in taus:
                r = hopping(tau, relief, f, runs, random.Random(4000 + tau))
                print("| %d | %.2f | %.0f | %.0f |" % (tau, r["stall_pct"], r["max_gap_min"], r["max_gap_p95_min"]))


if __name__ == "__main__":
    main()
