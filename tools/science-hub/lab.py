"""Architectures of `docs/analysis/ai-research-protocol-2026-12-25.md`, participants simulated on one GPU.

    python -I tools/science-hub/lab.py ensemble <data dir> <out dir>    1,000 participants each searching alone
    python -I tools/science-hub/lab.py long     <data dir> <out dir>    long candidates (E1-A) and federated averaging

A GPU launch is bound by the length of one candidate, not by their number: independent runs are put in the same launch.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import backends as B  # noqa: E402
import datasets as D  # noqa: E402
import net as N  # noqa: E402
import science as S  # noqa: E402

ORDER = ("9001", "1004", "1003", "15001", "8006", "9004", "23012", "storm", "8010")
MEMBERS = 1_000
ROUNDS = 6
PER_MEMBER = S.CPU_CANDIDATES_PER_THREAD
LONG_STEPS = 8 * S.STEPS
LONG_CANDIDATES = 100  # the compute of 100 participants of 8 candidates, eight times longer each
LONG_SAMPLES = 3
FEDERATED_LEVELS = (1, 10, 100, 1_000)
FEDERATED_RATES = (1_024, 4_096, 16_384)
FEDERATED_HIDDEN = 16
FEDERATED_CLIP = 1 << 16


def who(*parts) -> bytes:
    return S.tagged("lab", *[str(p).encode() + b"|" for p in parts])


def save(path: Path, value) -> None:
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(value))
    tmp.replace(path)


def zero_error(backend, records, champion) -> int:
    return backend.run(records, [B.Job(0, 0, 0, champion.hidden, champion.weights)], 1, 0)[0].error


def improve(champion, error, jobs, results):
    """The hub's rule on one champion."""
    i = min(range(len(results)), key=lambda i: (results[i].error, i))
    if results[i].error * S.MARGIN < error * (S.MARGIN - 1):
        return S.Model(jobs[i].hidden, results[i].weights), results[i].error
    return champion, error


def ensemble(data_dir: Path, out: Path, names) -> None:
    backend = B.Cuda()
    for name in names:
        path = out / f"ensemble-{name}.json"
        if path.exists():
            continue
        started = time.monotonic()
        records = D.load(data_dir, name)
        start = S.zero_model(records.dim)
        first = zero_error(backend, records, start)
        members = [(start, first)] * MEMBERS
        for round_no in range(ROUNDS):
            for low in range(0, MEMBERS, 500):
                jobs = []
                for m in range(low, min(low + 500, MEMBERS)):
                    champion = members[m][0]
                    seed = S.unit_seed(records.sha256, champion.id(), who("member", m), round_no)
                    jobs += [S.derive(records.dim, champion, seed, j) for j in range(PER_MEMBER)]
                results = backend.run(records, jobs, S.BATCH, S.STEPS)
                for i, m in enumerate(range(low, min(low + 500, MEMBERS))):
                    a, b = i * PER_MEMBER, (i + 1) * PER_MEMBER
                    members[m] = improve(*members[m], jobs[a:b], results[a:b])
        save(path, {"dim": records.dim, "members": [{"hidden": c.hidden, "weights": list(c.weights), "error": e}
                                                    for c, e in members],
                    "seconds": round(time.monotonic() - started, 1)})
        print(f"{name}: {MEMBERS} members in {time.monotonic() - started:.0f} s", flush=True)
    print("all done")


def long_and_federated(data_dir: Path, out: Path, names) -> None:
    backend = B.Cuda()
    for name in names:
        path = out / f"long-{name}.json"
        if path.exists() and len(json.loads(path.read_text())["rounds"]) == ROUNDS:
            continue
        started = time.monotonic()
        records, test = D.load(data_dir, name), D.load(data_dir, name, "test")
        start = S.zero_model(records.dim)
        first = zero_error(backend, records, start)
        searches = [(start, first)] * LONG_SAMPLES
        fresh = S.fresh_weights(records.dim, FEDERATED_HIDDEN, who("federated start", name))
        shared = {(n, lr): fresh for n in FEDERATED_LEVELS for lr in FEDERATED_RATES}
        history = []
        for round_no in range(ROUNDS):
            jobs, spans = [], []
            for sample, (champion, _) in enumerate(searches):
                seed = S.unit_seed(records.sha256, champion.id(), who("long", sample), round_no)
                jobs += [S.derive(records.dim, champion, seed, j) for j in range(LONG_CANDIDATES)]
                spans.append((len(jobs) - LONG_CANDIDATES, len(jobs)))
            for (n, lr), weights in shared.items():
                for client in range(n):
                    state = int.from_bytes(who("client", name, n, lr, client, round_no)[:8], "little")
                    jobs.append(B.Job(lr, FEDERATED_CLIP, state, FEDERATED_HIDDEN, weights))
            results = backend.run(records, jobs, S.BATCH, LONG_STEPS)
            for sample, (a, b) in enumerate(spans):
                searches[sample] = improve(*searches[sample], jobs[a:b], results[a:b])
            at = LONG_SAMPLES * LONG_CANDIDATES
            for key in shared:
                n = key[0]
                columns = zip(*(r.weights for r in results[at:at + n]))
                shared[key] = tuple(int(sum(c) / n) for c in columns)
                at += n
            point = {"round": round_no, "seconds": round(time.monotonic() - started, 1),
                     "long": [{"selection": S.skill(backend, records, c), "test": S.skill(backend, test, c),
                               "hidden": c.hidden} for c, _ in searches],
                     "federated": {}}
            for (n, lr), weights in shared.items():
                model = S.Model(FEDERATED_HIDDEN, weights)
                point["federated"][f"{n}/{lr}"] = {"selection": S.skill(backend, records, model),
                                                   "test": S.skill(backend, test, model)}
            history.append(point)
            save(path, {"rounds": history})
            print(f"{name} round {round_no}: {point['seconds']} s", flush=True)
    print("all done")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("what", choices=("ensemble", "long"))
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--tasks", default="")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    N.low_priority()
    present = json.loads((args.data / "manifest.json").read_text())
    names = args.tasks.split(",") if args.tasks else [n for n in ORDER if n in present]
    (ensemble if args.what == "ensemble" else long_and_federated)(args.data, args.out, names)


if __name__ == "__main__":
    main()
