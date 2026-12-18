"""Swanomaly v1 (spec §14, ADR 0035): a per-table linear model of the descriptor from early
checkpoint features, with a split-conformal 90 % bound on the error norm.

The dataset comes from ``swanomaly-committee brain-dataset`` (features are computed in Rust only).
Inference in Rust is integer arithmetic; :func:`predict_int` and :func:`error_int` mirror it
exactly so the conformal bound and the metrics describe the served model, not a float twin.
Standard library only, so a training run is reproducible from the dataset file alone.
"""

from __future__ import annotations

import hashlib
import math
from dataclasses import dataclass
from pathlib import Path
from typing import Any

FORMAT = "swanomaly-linear/1"
LABEL = "Simulation-based insight. Not a real-world forecast."
ONE = 1 << 16
#: Percent of the highest-S rows held out of training for the grey-swan test (§14.4).
GREY_SWAN_PERCENT = 10
#: Seed-range split of the remaining rows: training, then calibration, then test (§14.2).
TRAIN_PERCENT = 70
CALIBRATION_PERCENT = 15
#: Conformal coverage of the error bound, percent (integer arithmetic: no float rounding).
COVERAGE_PERCENT = 90


@dataclass(frozen=True)
class Dataset:
    """Rows of ``index,s,<features>,<descriptor>`` with the column names."""

    features: list[str]
    dims: int
    rows: list[list[int]]
    snapshot: str

    def feature_row(self, row: list[int]) -> list[int]:
        return row[2 : 2 + len(self.features)]

    def target_row(self, row: list[int]) -> list[int]:
        return row[2 + len(self.features) :]


def read_dataset(path: Path) -> Dataset:
    """Reads a dataset CSV and records its SHA-256 (the data snapshot)."""
    raw = path.read_bytes()
    lines = raw.decode("ascii").strip().splitlines()
    header = lines[0].split(",")
    if header[:2] != ["index", "s"]:
        raise ValueError("a Brain dataset starts with the columns index,s")
    dims = sum(1 for h in header if h.startswith("d") and h[1:].isdigit())
    features = header[2 : len(header) - dims]
    rows = [[int(v) for v in line.split(",")] for line in lines[1:]]
    if any(len(r) != len(header) for r in rows):
        raise ValueError("ragged dataset row")
    return Dataset(features, dims, rows, hashlib.sha256(raw).hexdigest())


@dataclass(frozen=True)
class Split:
    train: list[list[int]]
    calibration: list[list[int]]
    test: list[list[int]]
    grey_swan: list[list[int]]


def split(rows: list[list[int]]) -> Split:
    """Holds out the top S decile (grey swans), then splits the rest by seed range."""
    by_s = sorted(rows, key=lambda r: (r[1], r[0]))
    n_grey = -(-len(rows) * GREY_SWAN_PERCENT // 100)
    grey = by_s[len(rows) - n_grey :]
    grey_ids = {r[0] for r in grey}
    rest = sorted((r for r in rows if r[0] not in grey_ids), key=lambda r: r[0])
    a = len(rest) * TRAIN_PERCENT // 100
    b = a + len(rest) * CALIBRATION_PERCENT // 100
    return Split(rest[:a], rest[a:b], rest[b:], sorted(grey, key=lambda r: r[0]))


def trunc_div(a: int, b: int) -> int:
    """Integer division rounding toward zero, as Rust's ``/`` on integers."""
    q = abs(a) // abs(b)
    return q if (a >= 0) == (b > 0) else -q


def standardise(features: list[list[int]]) -> tuple[list[int], list[int]]:
    """Integer means and standard deviations (at least 1) of each feature column."""
    n = len(features)
    means: list[int] = []
    scales: list[int] = []
    for j in range(len(features[0])):
        col = [f[j] for f in features]
        mean = trunc_div(sum(col), n)
        var = sum((x - mean) ** 2 for x in col) // n
        means.append(mean)
        scales.append(max(1, math.isqrt(var)))
    return means, scales


def z_int(f: list[int], means: list[int], scales: list[int]) -> list[int]:
    return [trunc_div((x - m) * ONE, s) for x, m, s in zip(f, means, scales, strict=True)]


def predict_int(model: dict[str, Any], f: list[int]) -> list[int]:
    """The Rust ``LinearModel::predict``: intercept + (sum of weight x z) >> 16."""
    z = z_int(f, model["feature_mean"], model["feature_scale"])
    return [
        b + (sum(wi * zi for wi, zi in zip(w, z, strict=True)) >> 16)
        for w, b in zip(model["weights"], model["intercept"], strict=True)
    ]


def error_int(model: dict[str, Any], f: list[int], actual: list[int]) -> int:
    """The Rust ``LinearModel::error``: integer Euclidean norm of the prediction error."""
    return math.isqrt(sum((p - a) ** 2 for p, a in zip(predict_int(model, f), actual, strict=True)))


def solve(a: list[list[float]], b: list[float]) -> list[float]:
    """Gaussian elimination with partial pivoting."""
    n = len(b)
    m = [[*row, rhs] for row, rhs in zip(a, b, strict=True)]
    for col in range(n):
        pivot = max(range(col, n), key=lambda r: abs(m[r][col]))
        if abs(m[pivot][col]) < 1e-12:
            raise ValueError("singular normal equations")
        m[col], m[pivot] = m[pivot], m[col]
        for r in range(n):
            if r != col:
                k = m[r][col] / m[col][col]
                m[r] = [x - k * y for x, y in zip(m[r], m[col], strict=True)]
    return [m[i][n] / m[i][i] for i in range(n)]


def ridge(z: list[list[float]], y: list[float], penalty: float) -> tuple[list[float], float]:
    """Ridge regression with an unpenalised intercept: weights and intercept."""
    p = len(z[0])
    x = [[*row, 1.0] for row in z]
    gram = [[sum(r[i] * r[j] for r in x) for j in range(p + 1)] for i in range(p + 1)]
    for i in range(p):
        gram[i][i] += penalty
    rhs = [sum(r[i] * t for r, t in zip(x, y, strict=True)) for i in range(p + 1)]
    sol = solve(gram, rhs)
    return sol[:p], sol[p]


def conformal_bound(errors: list[int]) -> int:
    """Split-conformal quantile: the ceil((n + 1) x coverage)-th smallest error (at least 1)."""
    ordered = sorted(errors)
    k = min(len(ordered), -(-(len(ordered) + 1) * COVERAGE_PERCENT // 100))
    return max(1, ordered[k - 1])


def train(data: Dataset, table_id: int, table_version: int, penalty: float = 1.0) -> dict[str, Any]:
    """Trains the model and writes its card (§14.4)."""
    parts = split(data.rows)
    if min(len(parts.train), len(parts.calibration), len(parts.test)) < 2:
        raise ValueError("too few rows to train, calibrate and test")
    feats = [data.feature_row(r) for r in parts.train]
    means, scales = standardise(feats)
    z = [[v / ONE for v in z_int(f, means, scales)] for f in feats]
    weights: list[list[int]] = []
    intercept: list[int] = []
    for j in range(data.dims):
        w, b = ridge(z, [float(data.target_row(r)[j]) for r in parts.train], penalty)
        weights.append([round(v) for v in w])
        intercept.append(round(b))
    model: dict[str, Any] = {
        "format": FORMAT,
        "table_id": table_id,
        "table_version": table_version,
        "features": data.features,
        "feature_mean": means,
        "feature_scale": scales,
        "weights": weights,
        "intercept": intercept,
        "conformal_q90": 1,
    }

    def errors(rows: list[list[int]]) -> list[int]:
        return [error_int(model, data.feature_row(r), data.target_row(r)) for r in rows]

    q = conformal_bound(errors(parts.calibration))
    model["conformal_q90"] = q
    mean_target = [
        trunc_div(sum(data.target_row(r)[j] for r in parts.train), len(parts.train)) for j in range(data.dims)
    ]
    baseline = [
        math.isqrt(sum((a - m) ** 2 for a, m in zip(data.target_row(r), mean_target, strict=True))) for r in parts.test
    ]
    test_err, grey_err = errors(parts.test), errors(parts.grey_swan)
    metrics = {
        "test_mean_error": sum(test_err) / len(test_err) / ONE,
        "test_baseline_mean_error": sum(baseline) / len(baseline) / ONE,
        "test_coverage_q90": sum(e <= q for e in test_err) / len(test_err),
        "grey_swan_mean_error": sum(grey_err) / max(1, len(grey_err)) / ONE,
        "grey_swan_coverage_q90": sum(e <= q for e in grey_err) / max(1, len(grey_err)),
        "conformal_q90": q / ONE,
        "ridge_penalty": penalty,
    }
    model["card"] = {
        "data_snapshot": data.snapshot,
        "rows": [len(parts.train), len(parts.calibration), len(parts.test), len(parts.grey_swan)],
        "metrics": metrics,
        "limits": (
            "Linear baseline on summary features of the first quarter of checkpoints. Trained on "
            "research-mode attempts; the grey-swan split (top S decile held out) measures how it "
            "degrades on extremes. The surprise ranks outcomes; it is not a probability."
        ),
        "intended_use": (
            "Surprise scoring for the Unknown Hunt (spec 13.4, 14.1) as operator tooling. "
            "Never feeds the protocol, the table draw or block validity (14.6)."
        ),
        "label": LABEL,
    }
    return model


def parity_fixture(model: dict[str, Any], data: Dataset, count: int) -> dict[str, Any]:
    """Rows with the predictions and errors of the integer path, for the Rust parity test."""
    rows = data.rows[:count]
    return {
        "model": model,
        "features": [data.feature_row(r) for r in rows],
        "descriptors": [data.target_row(r) for r in rows],
        "predictions": [predict_int(model, data.feature_row(r)) for r in rows],
        "errors": [error_int(model, data.feature_row(r), data.target_row(r)) for r in rows],
    }
