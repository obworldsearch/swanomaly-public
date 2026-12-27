"""How many volunteers one coordinator can serve: real workers over HTTP, real computations, real checks.

    python -I tools/science-hub/loadtest.py <data dir> --url http://127.0.0.1:8798 --miners 500 --size 8 [--wait-for-start]

`miners` identities register, each asks for a unit of `size` candidates, all the units are computed (on the graphics card, all in
one call: the client's time is not what is measured), then all are returned at once, `--parallel` connections at a time. Prints one
JSON line: seconds of each phase, latencies, verdicts, bytes. The hub's processor seconds are read by the caller around it.
Run the hub with a round longer than the test.
"""

from __future__ import annotations

import argparse
import json
import random
import statistics
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import backends as B  # noqa: E402
import net as N  # noqa: E402
import science as S  # noqa: E402


class Ready:
    """A backend that already has the results of the jobs it is about to be asked for."""

    name = "ready"

    def __init__(self, results) -> None:
        self.results = results

    def run(self, records, jobs, batch, steps):
        return self.results


def quantiles(values) -> dict:
    ordered = sorted(values)
    return {"median": round(statistics.median(ordered), 4), "p95": round(ordered[int(0.95 * (len(ordered) - 1))], 4),
            "max": round(ordered[-1], 4)}


def timed(function, *args):
    started = time.perf_counter()
    value = function(*args)
    return value, time.perf_counter() - started


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("--url", default="http://127.0.0.1:8798")
    parser.add_argument("--miners", type=int, default=100)
    parser.add_argument("--size", type=int, default=8)
    parser.add_argument("--mix", default="", help="mixed population, for example 8x200,8192x8 (size x workers)")
    parser.add_argument("--ca", type=Path, help="certificate of a hub that signs its own")
    parser.add_argument("--tasks", default="")
    parser.add_argument("--parallel", type=int, default=32)
    parser.add_argument("--device", default="gpu")
    args = parser.parse_args()
    N.low_priority()
    data = N.load(args.data, args.tasks)
    backend = N.pick_backend(args.device, 1)
    pool = ThreadPoolExecutor(args.parallel)
    mix = [tuple(map(int, part.split("x"))) for part in args.mix.split(",")] if args.mix else [(args.size, args.miners)]
    sizes = [size for size, workers_ in mix for _ in range(workers_)]
    random.Random(1).shuffle(sizes)  # the two kinds arrive mixed
    args.miners = len(sizes)
    out = {"miners": args.miners, "mix": [f"{s}x{n}" for s, n in mix], "parallel": args.parallel, "tls": bool(args.ca)}

    def register(i):
        return timed(lambda: N.Worker(args.url, dict(data), backend, max_candidates=sizes[i], ca=args.ca))

    started = time.perf_counter()
    registered = list(pool.map(register, range(args.miners)))
    out["register_s"] = round(time.perf_counter() - started, 2)
    workers = [w for w, _ in registered]

    started = time.perf_counter()
    asked = list(pool.map(lambda w: timed(w.post, "/task", {}), workers))
    out["task_s"] = round(time.perf_counter() - started, 2)
    out["task_latency"] = quantiles([t for _, t in asked])
    units = []
    for worker, ((code, task), _) in zip(workers, asked):
        if code == 200:
            champion = S.Model(task["hidden"], tuple(task["weights"]))
            unit = S.Unit(task["task"], task["unit_no"], task["count"], task["steps"], task["batch"], champion)
            units.append((worker, unit))
    out["units"] = len(units)

    started = time.perf_counter()
    prepared = []
    for name in sorted({u.task for _, u in units}):
        records, mine = data[name], [(w, u) for w, u in units if u.task == name]
        jobs = []
        for worker, unit in mine:
            seed = S.unit_seed(records.sha256, unit.champion.id(), worker.miner, unit.unit_no)
            jobs += [S.derive(records.dim, unit.champion, seed, j) for j in range(unit.count)]
        results = backend.run(records, jobs, mine[0][1].batch, mine[0][1].steps)
        at = 0
        for worker, unit in mine:
            work = S.compute(records, unit, worker.miner, Ready(results[at : at + unit.count]))
            at += unit.count
            s = work.submission
            message = {"champion": s.champion_hash.hex(), "root": s.root.hex(), "best": s.best,
                       "hidden": s.model.hidden, "weights": list(s.model.weights), "error": s.error}
            prepared.append((worker, work, message))
    out["compute_s"] = round(time.perf_counter() - started, 2)

    print("returning", flush=True)
    started = time.perf_counter()
    answered = list(pool.map(lambda p: timed(p[0].answer, p[1], p[2]), prepared))
    out["return_s"] = round(time.perf_counter() - started, 2)
    out["return_latency"] = quantiles([t for _, t in answered])
    verdicts: dict[str, int] = {}
    for verdict, _ in answered:
        verdicts[verdict] = verdicts.get(verdict, 0) + 1
    out["verdicts"] = verdicts
    out["bytes_sent_per_worker"] = sum(w.sent for w in workers) // max(1, len(workers))
    out["bytes_received_per_worker"] = sum(w.received for w in workers) // max(1, len(workers))
    print(json.dumps(out), flush=True)


if __name__ == "__main__":
    main()
