"""Today's training, the baseline of amendment 2: one step per block drawn on the table, with the mainnet profile.

    python -I tools/train-hub/per_block.py <data dir> <out.json> [--seconds 100]
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hub as H  # noqa: E402
from bench import low_priority  # noqa: E402

PROFILE = Path(__file__).resolve().parents[1] / "real-data" / "profile-mainnet-2026-12.json"
CLIP = 262_144  # TRAIN_CLIP_DEFAULT
TESS = {"table_id": 8_010, "hidden": 0, "k": 32, "lr_q16": 32_768}  # ADR 0172: a logistic model, every block
DAYS = (1, 7, 30)


def settings() -> list[dict]:
    return sorted([*json.loads(PROFILE.read_text())["tables"], TESS], key=lambda t: t["table_id"])


def steps_per_day(table_id: int) -> float:
    return 720.0 if table_id == 8_010 else 720.0 / 7


def run(data: H.Data, s: dict) -> dict:
    hidden = s["hidden"]
    weights = H.m.init_weights(data.dim, hidden, H.real.init_seed(data.table_id))
    grad = H.kernels(data.dim, hidden)[1]
    mask = (1 << 64) - 1
    state = data.table_id * 0x1000193
    n_params = H.m.params(data.dim, hidden)
    marks = {round(d * steps_per_day(data.table_id)): d for d in DAYS}
    out = {}
    start = time.process_time()
    for step in range(1, max(marks) + 1):
        batch = []
        for _ in range(s["k"]):
            state = (state + 0x9E3779B97F4A7C15) & mask
            z = ((state ^ (state >> 30)) * 0xBF58476D1CE4E5B9) & mask
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & mask
            batch.append(data.example((z ^ (z >> 31)) % data.n_train))
        total = [0] * n_params
        grad(weights, batch, total)
        mean = [H.m.div_trunc(v, len(batch)) for v in total]
        weights = H.m.apply_update(weights, H.m.clip_l2(mean, CLIP), s["lr_q16"])
        if step in marks:
            model = H.Model(hidden, tuple(weights))
            out[str(marks[step])] = {"steps": step, "test": H.skill(data, model, data.test)}
    return {"days": out, "cpu": time.process_time() - start, "hidden": hidden}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seconds", type=float, default=100.0)
    args = parser.parse_args()
    low_priority()
    done = json.loads(args.out.read_text()) if args.out.exists() else {}
    deadline = time.monotonic() + args.seconds
    for s in settings():
        key = str(s["table_id"])
        if key in done:
            continue
        if time.monotonic() > deadline:
            print("stopped; run again to continue")
            return
        done[key] = run(H.Data(args.data / f"{key}.rds"), s)
        args.out.write_text(json.dumps(done))
    for key, v in sorted(done.items(), key=lambda kv: int(kv[0])):
        print(key, "hidden", v["hidden"], {d: (x["steps"], round(x["test"], 4)) for d, x in v["days"].items()},
              f"cpu {v['cpu']:.0f} s")


if __name__ == "__main__":
    main()
