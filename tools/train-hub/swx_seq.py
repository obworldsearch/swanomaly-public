"""Richer inputs for the storm task (protocol `ai-swx-sequence-protocol-2026-12-24.md`).

    python -I tools/train-hub/swx_seq.py <SWX-01 dir> <work dir> [--seconds 100] [--report]

Builds `<work dir>/swx.bin` once, then trains; run the same command again to continue.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import math
import statistics
import struct
import sys
import time
from array import array
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hub as H  # noqa: E402
from bench import low_priority, save  # noqa: E402

WORDS = [(9, 999.9), (17, 999.9), (24, 999.9), (25, 9999.0), (29, 99.99)]  # 1-based column, fill value
WINDOWS = [(1, 1), (2, 3), (4, 6), (7, 12), (13, 24), (25, 48)]  # hours back
N_COLS = 48  # 0-4 current, 5-37 history, 38-45 past Kp, 46-47 one rotation earlier
VARIANTS = {
    "V0": list(range(0, 5)),
    "P": list(range(38, 46)),
    "V1": list(range(5, 38)),
    "V2": list(range(5, 46)),
    "V3": list(range(5, 48)),
}
SEEDS = (1, 2, 3)
HIDDEN = (0, 8, 32)
RATES = (1_024, 4_096, 16_384)
MARKS = (4_000, 16_000)
CLIP = 1 << 16
CHUNK = 250
SPLITS = ((1981, 2015), (2016, 2019), (2020, 2025))
HEAD = struct.Struct("<III")
REC = struct.Struct("<" + "i" * N_COLS + "BH")
_M64 = (1 << 64) - 1


def read_omni(path: Path) -> tuple[dt.datetime, list[array]]:
    """One array per word over consecutive hours from the first hour kept; NaN marks a missing value."""
    start = dt.datetime(1980, 11, 1)
    hours = int((dt.datetime(2026, 1, 3) - start).total_seconds() // 3600)
    out = [array("d", [math.nan]) * hours for _ in WORDS]
    with open(path, encoding="ascii") as f:
        for line in f:
            t = line.split()
            if len(t) < 49 or int(t[0]) < 1980:
                continue
            i = int((dt.datetime(int(t[0]), 1, 1) - start).total_seconds() // 3600) + (int(t[1]) - 1) * 24 + int(t[2])
            if not 0 <= i < hours:
                continue
            for k, (w, fill) in enumerate(WORDS):
                v = float(t[w - 1])
                if not (abs(v - fill) < 1e-6 or v >= fill):
                    out[k][i] = v
    return start, out


def read_kp(path: Path) -> dict:
    kp = {}
    with open(path, encoding="ascii") as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            t = line.split()
            kp[dt.datetime(int(t[0]), int(t[1]), int(t[2]), int(float(t[3])))] = float(t[7])
    return kp


def build(data: Path, out: Path) -> None:
    start, omni = read_omni(data / "omni2_all_years.dat")
    kp = read_kp(data / "gfz-Kp_ap_since_1932.txt")
    three = dt.timedelta(hours=3)

    def window(k: int, i: int, first: int, last: int) -> list[float]:
        return [v for v in (omni[k][i - b] for b in range(first, last + 1)) if not math.isnan(v)]

    rows = []  # (split, year, values or None, label)
    for t in sorted(kp):
        if not 1981 <= t.year <= 2025:
            continue
        i = int((t - start).total_seconds() // 3600)
        current = [window(k, i, 1, 6) for k in range(len(WORDS))]
        if any(len(v) < 4 for v in current):
            continue
        future = [kp.get(t + three * n) for n in range(8)]
        if any(v is None for v in future):
            continue
        values: list[float | None] = [sum(v) / len(v) for v in current]
        for k in range(len(WORDS)):
            for first, last in WINDOWS:
                v = window(k, i, first, last)
                values.append(sum(v) / len(v) if 2 * len(v) >= last - first + 1 else None)
        for k, hours, pick in ((1, 6, min), (1, 24, min), (3, 24, max)):
            v = window(k, i, 1, hours)
            values.append(pick(v) if 2 * len(v) >= hours else None)
        values += [kp.get(t - three * n) for n in range(1, 9)]
        then = t - dt.timedelta(days=27)
        before = [v for v in (kp.get(then + three * n) for n in range(8)) if v is not None]
        values.append(max(before) if before else None)
        j = int((then - start).total_seconds() // 3600)
        v = [x for x in (omni[3][j + b] for b in range(24)) if not math.isnan(x)] if j >= 0 else []
        values.append(sum(v) / len(v) if len(v) >= 12 else None)
        split = next(s for s, (a, b) in enumerate(SPLITS) if a <= t.year <= b)
        rows.append((split, t.year, values, 1 if max(future) >= 5.0 else 0))

    stats = []
    for c in range(N_COLS):
        col = [r[2][c] for r in rows if r[0] == 0 and r[2][c] is not None]
        mean = sum(col) / len(col)
        sd = math.sqrt(sum((v - mean) ** 2 for v in col) / len(col)) or 1.0
        stats.append((mean, sd))
    counts = [sum(r[0] == s for r in rows) for s in range(3)]
    blob = bytearray(HEAD.pack(*counts))
    for _, year, values, label in sorted(rows, key=lambda r: r[0]):  # stable: time order inside a split
        z = [0.0 if v is None else max(-8.0, min(8.0, (v - m) / s)) for v, (m, s) in zip(values, stats)]
        blob += REC.pack(*[int(round(v * 65536)) for v in z], label, year)
    out.write_bytes(bytes(blob))
    print("records: train %d, selection %d, test %d" % tuple(counts))


class Set:
    def __init__(self, path: Path) -> None:
        self.raw = path.read_bytes()
        self.counts = HEAD.unpack_from(self.raw)
        self.rate = sum(self.raw[HEAD.size + i * REC.size + 4 * N_COLS] for i in range(self.counts[0])) * 65_536 // self.counts[0]

    def record(self, index: int, cols: list[int]) -> tuple[list[int], int, int]:
        row = REC.unpack_from(self.raw, HEAD.size + index * REC.size)
        return [row[c] for c in cols], row[N_COLS] << 16, row[N_COLS + 1]

    def span(self, split: int) -> range:
        first = sum(self.counts[:split])
        return range(first, first + self.counts[split])


def evaluate(data: Set, cols: list[int], hidden: int, weights: list[int], split: int) -> tuple[float, dict]:
    sse = H.kernels(len(cols), hidden)[0]
    years: dict[int, list] = {}
    for i in data.span(split):
        x, t, year = data.record(i, cols)
        years.setdefault(year, []).append((x, t))
    total = base = 0
    by_year = {}
    for year, records in sorted(years.items()):
        e, b = sse(weights, records), sum((data.rate - t) ** 2 for _, t in records)
        by_year[str(year)] = 1 - e / b
        total, base = total + e, base + b
    return 1 - total / base, by_year


def advance(data: Set, cols: list[int], hidden: int, lr: int, run: dict, upto: int) -> None:
    dim = len(cols)
    grad = H.kernels(dim, hidden)[1]
    n_params = H.m.params(dim, hidden)
    weights, state = run["weights"], run["rng"]
    for _ in range(upto - run["step"]):
        batch = []
        for _ in range(H.BATCH):
            state = (state + 0x9E3779B97F4A7C15) & _M64
            z = ((state ^ (state >> 30)) * 0xBF58476D1CE4E5B9) & _M64
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & _M64
            x, t, _year = data.record((z ^ (z >> 31)) % data.counts[0], cols)
            batch.append((x, t))
        total = [0] * n_params
        grad(weights, batch, total)
        weights = H.m.apply_update(weights, H.m.clip_l2([H.m.div_trunc(v, H.BATCH) for v in total], CLIP), lr)
    run.update(weights=weights, rng=state, step=upto)


def work(data: Set, out: Path, state: dict, deadline: float) -> bool:
    for seed in SEEDS:
        for name, cols in VARIANTS.items():
            for hidden in HIDDEN:
                for lr in RATES:
                    key = f"{name}-{seed}-{hidden}-{lr}"
                    run = state.get(key)
                    if run and str(MARKS[-1]) in run["marks"]:
                        continue
                    if run is None:
                        init = H.h.tagged_hash("swanomaly/v1/hub/swx-seq", bytes([seed]))
                        run = state[key] = {"step": 0, "rng": seed * 0x1000193 + 9001, "marks": {},
                                            "weights": H.m.init_weights(len(cols), hidden, init)}
                    for mark in MARKS:
                        while run["step"] < mark:
                            if time.monotonic() > deadline:
                                save(out, state)
                                return False
                            advance(data, cols, hidden, lr, run, min(mark, run["step"] + CHUNK))
                        if str(mark) not in run["marks"]:
                            sel = evaluate(data, cols, hidden, run["weights"], 1)[0]
                            test, by_year = evaluate(data, cols, hidden, run["weights"], 2)
                            run["marks"][str(mark)] = [sel, test, by_year]
                    save(out, state)
    return True


def report(state: dict) -> None:
    chosen: dict[str, list] = {}
    for name in VARIANTS:
        for seed in SEEDS:
            got = [(m[0], m[1], m[2], hidden, lr, int(mark))
                   for hidden in HIDDEN for lr in RATES
                   for mark, m in state.get(f"{name}-{seed}-{hidden}-{lr}", {}).get("marks", {}).items()]
            if len(got) == len(HIDDEN) * len(RATES) * len(MARKS):
                chosen.setdefault(name, []).append(max(got, key=lambda g: g[0]))
    print("variant | inputs | test skill median [min, max] | per seed: hidden, rate, steps")
    for name, runs in chosen.items():
        tests = [r[1] for r in runs]
        print(f"{name} | {len(VARIANTS[name])} | {statistics.median(tests):+.3f} [{min(tests):+.3f}, {max(tests):+.3f}] | "
              + "; ".join(f"h{r[3]} {r[4]} {r[5]}" for r in runs))
    for a, b in (("V1", "V0"), ("V2", "P"), ("V2", "V0"), ("V3", "V2"), ("P", "V0")):
        if len(chosen.get(a, [])) == len(SEEDS) and len(chosen.get(b, [])) == len(SEEDS):
            gain = statistics.median(r[1] for r in chosen[a]) - statistics.median(r[1] for r in chosen[b])
            years = sorted(chosen[a][0][2])
            better = sum(statistics.median(r[2][y] for r in chosen[a]) > statistics.median(r[2][y] for r in chosen[b])
                         for y in years)
            print(f"{a} - {b}: {gain:+.3f}, higher in {better}/{len(years)} years -> "
                  + ("beats" if gain >= 0.01 and better >= 4 else "does not beat"))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--seconds", type=float, default=100.0)
    parser.add_argument("--report", action="store_true")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    low_priority()
    cache, out = args.work / "swx.bin", args.work / "swx.json"
    state = json.loads(out.read_text()) if out.exists() else {}
    if args.report:
        report(state)
        return
    if not cache.exists():
        build(args.data, cache)
        return
    print("all done" if work(Set(cache), out, state, time.monotonic() + args.seconds) else "stopped; run again")


if __name__ == "__main__":
    main()
