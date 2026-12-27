"""Where compute stops paying: ordinary training at growing lengths, on each data file (amendment 3, part A).

    python -I tools/train-hub/ceiling.py <data dir> <out.json> [--seconds 100] [--report]

Stops after `--seconds` and saves weights and position; run the same command again to continue.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hub as H  # noqa: E402
from bench import low_priority, save  # noqa: E402

HIDDEN = (0, 8, 32)
RATES = (1_024, 4_096, 16_384)
MARKS = (1_000, 4_000, 16_000, 64_000)
CLIP = 1 << 16
CHUNK = 250
_M64 = (1 << 64) - 1


def advance(data: H.Data, run: dict, lr: int, hidden: int, upto: int) -> None:
    grad = H.kernels(data.dim, hidden)[1]
    n_params = H.m.params(data.dim, hidden)
    weights, state = run["weights"], run["rng"]
    for _ in range(upto - run["step"]):
        batch = []
        for _ in range(H.BATCH):
            state = (state + 0x9E3779B97F4A7C15) & _M64
            z = ((state ^ (state >> 30)) * 0xBF58476D1CE4E5B9) & _M64
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & _M64
            batch.append(data.example((z ^ (z >> 31)) % data.n_train))
        total = [0] * n_params
        grad(weights, batch, total)
        weights = H.m.apply_update(weights, H.m.clip_l2([H.m.div_trunc(v, H.BATCH) for v in total], CLIP), lr)
    run.update(weights=weights, rng=state, step=upto)


def work(directory: Path, out: Path, state: dict, deadline: float) -> bool:
    for table_id in H.TASKS:
        data = None
        for hidden in HIDDEN:
            for lr in RATES:
                key = f"{table_id}-{hidden}-{lr}"
                run = state.get(key)
                if run and run["step"] >= MARKS[-1]:
                    continue
                data = data or H.Data(directory / f"{table_id}.rds")
                if run is None:
                    start = H.m.init_weights(data.dim, hidden, H.real.init_seed(table_id))
                    run = state[key] = {"step": 0, "rng": table_id, "weights": start, "marks": {}, "cpu": 0.0}
                for mark in MARKS:
                    while run["step"] < mark:
                        if time.monotonic() > deadline:
                            save(out, state)
                            return False
                        t0 = time.process_time()
                        advance(data, run, lr, hidden, min(mark, run["step"] + CHUNK))
                        run["cpu"] += time.process_time() - t0
                    if str(mark) not in run["marks"]:
                        model = H.Model(hidden, tuple(run["weights"]))
                        run["marks"][str(mark)] = [H.skill(data, model, data.selection), H.skill(data, model, data.test)]
                save(out, state)
    return True


def report(state: dict) -> None:
    print("task | hidden | test skill at " + " / ".join(str(m) for m in MARKS) + " steps (rate chosen on selection)")
    for table_id in H.TASKS:
        for hidden in HIDDEN:
            cells = []
            for mark in MARKS:
                got = [state[k]["marks"][str(mark)] for k in (f"{table_id}-{hidden}-{lr}" for lr in RATES)
                       if k in state and str(mark) in state[k]["marks"]]
                cells.append(f"{max(got)[1]:+.3f}" if len(got) == len(RATES) else "-")
            print(f"{table_id} | {hidden} | " + " / ".join(cells))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seconds", type=float, default=100.0)
    parser.add_argument("--report", action="store_true")
    args = parser.parse_args()
    state = json.loads(args.out.read_text()) if args.out.exists() else {}
    if not args.report:
        low_priority()
        print("all done" if work(args.data, args.out, state, time.monotonic() + args.seconds) else "stopped; run again")
    if args.report:
        report(state)


if __name__ == "__main__":
    main()
