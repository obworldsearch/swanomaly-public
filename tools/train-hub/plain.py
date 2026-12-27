"""One machine, no hub: ordinary sequential training, the comparison of amendment 1.

    python -I tools/train-hub/plain.py <data dir> <out.json> [--seconds 100]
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

STEPS = 20_000
CONFIGS = [(hidden, lr) for hidden in (0, 8) for lr in (1_024, 4_096, 16_384)]
CLIP = 1 << 16


def train(data: H.Data, hidden: int, lr: int) -> H.Model:
    weights = H.m.init_weights(data.dim, hidden, H.real.init_seed(data.table_id))
    grad = H.kernels(data.dim, hidden)[1]
    mask = (1 << 64) - 1
    state = data.table_id
    n_params = H.m.params(data.dim, hidden)
    for _ in range(STEPS):
        batch = []
        for _ in range(H.BATCH):
            state = (state + 0x9E3779B97F4A7C15) & mask
            z = ((state ^ (state >> 30)) * 0xBF58476D1CE4E5B9) & mask
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & mask
            batch.append(data.example((z ^ (z >> 31)) % data.n_train))
        total = [0] * n_params
        grad(weights, batch, total)
        weights = H.m.apply_update(weights, H.m.clip_l2([H.m.div_trunc(v, H.BATCH) for v in total], CLIP), lr)
    return H.Model(hidden, tuple(weights))


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seconds", type=float, default=100.0)
    args = parser.parse_args()
    low_priority()
    done = json.loads(args.out.read_text()) if args.out.exists() else {}
    deadline = time.monotonic() + args.seconds
    loaded: dict[int, H.Data] = {}
    for table_id in H.TASKS:
        for hidden, lr in CONFIGS:
            key = f"{table_id}-{hidden}-{lr}"
            if key in done:
                continue
            if time.monotonic() > deadline:
                print("stopped; run again to continue")
                return
            data = loaded.get(table_id) or loaded.setdefault(table_id, H.Data(args.data / f"{table_id}.rds"))
            start = time.process_time()
            model = train(data, hidden, lr)
            done[key] = {"table": table_id, "hidden": hidden, "lr": lr, "cpu": time.process_time() - start,
                         "selection": H.skill(data, model, data.selection), "test": H.skill(data, model, data.test)}
            args.out.write_text(json.dumps(done))
    for table_id in H.TASKS:
        mine = [v for v in done.values() if v["table"] == table_id]
        best = max(mine, key=lambda v: v["selection"])
        print(f"{table_id}: test {best['test']:+.4f} selection {best['selection']:+.4f} hidden {best['hidden']} lr {best['lr']} "
              f"cpu of all six {sum(v['cpu'] for v in mine):.0f} s")


if __name__ == "__main__":
    main()
