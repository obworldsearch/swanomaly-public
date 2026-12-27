"""Reference methods in floating point, for the comparison of the protocol. Needs numpy and scipy (the discovery image).

    python references.py <data dir> <out dir>

Logistic regression fitted to convergence, and a network of one hidden layer of 32 units trained with Adam. Inputs are read as the
integer files give them (Q16, clamped), scores are Brier skill against the training rate, chosen on the selection records.
"""

from __future__ import annotations

import json
import struct
import sys
from pathlib import Path

import numpy as np
from scipy.optimize import minimize


def read(path: Path):
    raw = path.read_bytes()
    magic, dim, n_train, n_score = struct.unpack_from("<4sIQQ", raw)
    assert magic == b"SREC"
    body = np.frombuffer(raw, "<i4", offset=24).reshape(n_train + n_score, dim + 1)
    x = np.clip(body[:, :dim], -8 * 65_536, 8 * 65_536) / 65_536.0
    y = body[:, dim].astype(float)
    return x[:n_train], y[:n_train], x[n_train:], y[n_train:]


def sigmoid(z):
    return 1.0 / (1.0 + np.exp(-np.clip(z, -30, 30)))


def skill(p, y, rate):
    return float(1.0 - np.sum((p - y) ** 2) / np.sum((rate - y) ** 2))


def logistic(x, y):
    xx = np.hstack([x, np.ones((len(x), 1))])

    def loss(w):
        z = xx @ w
        value = np.mean(np.logaddexp(0, z) - y * z) + 1e-6 * w @ w
        return value, xx.T @ (sigmoid(z) - y) / len(y) + 2e-6 * w

    w = minimize(loss, np.zeros(xx.shape[1]), jac=True, method="L-BFGS-B", options={"maxiter": 2_000}).x
    return lambda q: sigmoid(q @ w[:-1] + w[-1])


def network(x, y, selection, seed, hidden=32, steps=30_000, batch=64, rate=3e-3):
    rng = np.random.default_rng(seed)
    w1 = rng.normal(0, 1 / np.sqrt(x.shape[1]), (x.shape[1], hidden))
    b1, w2, b2 = np.zeros(hidden), rng.normal(0, 1 / np.sqrt(hidden), hidden), np.zeros(())
    params = [w1, b1, w2, b2]
    first = [np.zeros_like(p) for p in params]
    second = [np.zeros_like(p) for p in params]
    sx, sy, train_rate = *selection, y.mean()
    best = (-np.inf, None)
    for step in range(1, steps + 1):
        i = rng.integers(0, len(x), batch)
        z = x[i] @ params[0] + params[1]
        a = np.maximum(z, 0)
        err = (sigmoid(a @ params[2] + params[3]) - y[i]) / batch
        d = np.outer(err, params[2]) * (z > 0)
        grads = [x[i].T @ d + 1e-5 * params[0], d.sum(0), a.T @ err + 1e-5 * params[2], err.sum()]
        for k, g in enumerate(grads):
            first[k] = 0.9 * first[k] + 0.1 * g
            second[k] = 0.999 * second[k] + 0.001 * g * g
            params[k] = params[k] - rate * (first[k] / (1 - 0.9**step)) / (np.sqrt(second[k] / (1 - 0.999**step)) + 1e-8)
        if step % 1_000 == 0:
            frozen = [p.copy() for p in params]
            model = lambda q, f=frozen: sigmoid(np.maximum(q @ f[0] + f[1], 0) @ f[2] + f[3])  # noqa: E731
            got = skill(model(sx), sy, train_rate)
            if got > best[0]:
                best = (got, model)
    return best[1]


def main() -> None:
    data, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((data / "manifest.json").read_text())
    result = {}
    for name in sorted(manifest):
        x, y, sx, sy = read(data / f"{name}.selection.srec")
        _, _, tx, ty = read(data / f"{name}.test.srec")
        rate = y.mean()

        def scores(model, cols=slice(None)):
            return {"selection": skill(model(sx[:, cols]), sy, rate), "test": skill(model(tx[:, cols]), ty, rate)}

        entry = {"logistic": scores(logistic(x, y))}
        runs = [scores(network(x, y, (sx, sy), seed)) for seed in (1, 2, 3)]
        entry["network"] = max(runs, key=lambda r: r["selection"])
        if name == "storm":
            past = slice(33, 41)  # the eight past Kp values
            entry["persistence"] = scores(logistic(x[:, past], y), past)
        result[name] = entry
        print(name, json.dumps(entry), flush=True)
        (out / "references.json").write_text(json.dumps(result, indent=1))


if __name__ == "__main__":
    main()
