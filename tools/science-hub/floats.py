"""Floating point side of `ai-research-protocol-2026-12-25.md`: how much the data carry (E1-C), bigger and specialised models
(E2), and the evaluation of the integer ensembles. Needs numpy and scipy (the discovery image).

    python floats.py curve    <data dir> <out dir>   learning curve, bigger networks, experts on groups of inputs
    python floats.py ensemble <data dir> <out dir>   test skill of the first 1, 10, 100, 1,000 members of each ensemble
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from references import logistic, network, read, skill  # noqa: E402

SEEDS = (1, 2, 3)
FRACTIONS = (0.25, 0.5, 1.0)
WIDTHS = (32, 128, 512)
GROUPS = (2, 4)
LEVELS = (1, 10, 100, 1_000)
ONE = 65_536
KNOTS = np.array([22, 60, 162, 439, 1179, 3108, 7812, 17625, 32768, 47911, 57724, 62428, 64357, 65097, 65374, 65476, 65514])


def curve(data: Path, out: Path) -> None:
    manifest = json.loads((data / "manifest.json").read_text())
    path = out / "floats.json"
    result = json.loads(path.read_text()) if path.exists() else {}
    for name in sorted(manifest, key=lambda n: manifest[n]["train"]):
        if name in result:
            continue
        x, y, sx, sy = read(data / f"{name}.selection.srec")
        _, _, tx, ty = read(data / f"{name}.test.srec")
        rate = y.mean()

        def fit(rows, cols, hidden, seed):
            """Predictions on the test records of a network trained on `rows` and `cols`, chosen on the selection records."""
            return network(x[rows][:, cols], y[rows], (sx[:, cols], sy), seed, hidden=hidden)(tx[:, cols])

        every, all_cols = np.arange(len(x)), np.arange(x.shape[1])
        entry = {"curve": {}, "width": {}, "experts": {}}
        for fraction in FRACTIONS:
            runs = {"logistic": [], "network": []}
            for seed in SEEDS:
                rows = np.random.default_rng(100 + seed).permutation(len(x))[: int(len(x) * fraction)]
                runs["logistic"].append(skill(logistic(x[rows], y[rows])(tx), ty, rate))
                runs["network"].append(skill(fit(rows, all_cols, 32, seed), ty, rate))
            entry["curve"][str(fraction)] = runs
        entry["width"]["32"] = entry["curve"]["1.0"]["network"]
        for hidden in WIDTHS[1:]:
            entry["width"][str(hidden)] = [skill(fit(every, all_cols, hidden, seed), ty, rate) for seed in SEEDS]
        for k in GROUPS:
            if x.shape[1] < k:
                continue
            scores = []
            for seed in SEEDS:
                parts = [fit(every, cols, 32 // k, seed) for cols in np.array_split(all_cols, k)]
                scores.append(skill(np.mean(parts, axis=0), ty, rate))
            entry["experts"][str(k)] = scores
        result[name] = entry
        path.write_text(json.dumps(result, indent=1))
        print(name, json.dumps({k: {a: (np.round(np.median(b), 3) if isinstance(b, list) else
                                         {c: round(float(np.median(d)), 3) for c, d in b.items()}) for a, b in v.items()}
                                for k, v in entry.items()}, default=float), flush=True)
    print("all done")


def integer_predict(features: np.ndarray, dim: int, hidden: int, weights) -> np.ndarray:
    """The chain's integer forward pass (Q16 probabilities), on clamped integer inputs."""
    w = np.array(weights, dtype=np.int64)
    if hidden == 0:
        logit = (features @ w[:dim] >> 16) + w[dim]
    else:
        w1 = w[: hidden * dim].reshape(hidden, dim)
        b1 = w[hidden * dim: hidden * dim + hidden]
        w2 = w[hidden * dim + hidden: hidden * dim + 2 * hidden]
        a = np.clip((features @ w1.T >> 16) + b1, 0, 256 * ONE)
        logit = (a @ w2 >> 16) + w[-1]
    logit = np.clip(np.clip(logit, -16 * ONE, 16 * ONE), -8 * ONE, 8 * ONE - 1) + 8 * ONE
    k, frac = logit >> 16, logit & (ONE - 1)
    return KNOTS[k] + ((KNOTS[k + 1] - KNOTS[k]) * frac >> 16)


def integer_records(path: Path):
    raw = path.read_bytes()
    dim, n_train, n_score = (int.from_bytes(raw[a:b], "little") for a, b in ((4, 8), (8, 16), (16, 24)))
    body = np.frombuffer(raw, "<i4", offset=24).reshape(n_train + n_score, dim + 1).astype(np.int64)
    x, y = np.clip(body[:, :dim], -8 * ONE, 8 * ONE), body[:, dim]
    rate = int(y[:n_train].sum()) * ONE // n_train
    return dim, x[n_train:], y[n_train:] * ONE, rate


def ensemble(data: Path, out: Path) -> None:
    result = {}
    for path in sorted(out.glob("ensemble-*.json")):
        name = path.stem.removeprefix("ensemble-")
        members = json.loads(path.read_text())["members"]
        entry = {}
        for part in ("selection", "test"):
            dim, x, y, rate = integer_records(data / f"{name}.{part}.srec")
            baseline = float(np.sum((rate - y).astype(float) ** 2))
            total = np.zeros(len(y))
            for n, member in enumerate(members, 1):
                p = integer_predict(x, dim, member["hidden"], member["weights"])
                if part == "selection" and int(np.sum((p - y) ** 2)) != member["error"]:
                    raise SystemExit(f"{name}: member {n} does not reproduce the error of the graphics card")
                total += p
                if n in LEVELS:
                    mean = total / n
                    entry.setdefault(str(n), {})[part] = 1.0 - float(np.sum((mean - y) ** 2)) / baseline
        result[name] = entry
        print(name, {n: round(v["test"], 3) for n, v in entry.items()}, flush=True)
        (out / "ensemble-scores.json").write_text(json.dumps(result, indent=1))
    print("all done")


if __name__ == "__main__":
    data, out = Path(sys.argv[2]), Path(sys.argv[3])
    {"curve": curve, "ensemble": ensemble}[sys.argv[1]](data, out)
