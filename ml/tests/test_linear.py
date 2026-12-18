"""Brain v1 training: splits, integer inference, ridge fit, conformal bound, parity fixture."""

from __future__ import annotations

import json
import random
from pathlib import Path
from typing import Any

import pytest

from swanomaly_ml.linear import (
    LABEL,
    ONE,
    conformal_bound,
    error_int,
    predict_int,
    read_dataset,
    split,
    train,
    trunc_div,
)

DATA = Path(__file__).parent / "data"


def synthetic(path: Path, n: int = 400, noise: int = ONE // 50) -> Path:
    """d0 = 0.5 f0 - 0.25 f1 + noise, d1 = f1; S grows with f0."""
    rng = random.Random(7)
    lines = ["index,s,f0,f1,d0,d1"]
    for i in range(n):
        f0, f1 = rng.randint(-2 * ONE, 2 * ONE), rng.randint(-ONE, ONE)
        d0 = f0 // 2 - f1 // 4 + rng.randint(-noise, noise)
        lines.append(f"{i},{f0 << 16},{f0},{f1},{d0},{f1}")
    path.write_text("\n".join(lines) + "\n")
    return path


def test_rust_integer_division_and_shift() -> None:
    assert (trunc_div(-7, 2), trunc_div(7, 2), trunc_div(7, -2), trunc_div(-7, -2)) == (-3, 3, -3, 3)
    assert -3 >> 1 == -2  # Arithmetic shift floors, as in Rust on signed integers.


def test_split_holds_out_the_top_decile_and_splits_by_seed_range(tmp_path: Path) -> None:
    data = read_dataset(synthetic(tmp_path / "d.csv"))
    parts = split(data.rows)
    assert len(parts.grey_swan) == 40
    assert min(r[1] for r in parts.grey_swan) >= max(r[1] for r in parts.train + parts.calibration + parts.test)
    assert (len(parts.train), len(parts.calibration), len(parts.test)) == (252, 54, 54)
    assert max(r[0] for r in parts.train) < min(r[0] for r in parts.calibration)
    assert max(r[0] for r in parts.calibration) < min(r[0] for r in parts.test)


def test_training_recovers_a_linear_relation_and_covers(tmp_path: Path) -> None:
    data = read_dataset(synthetic(tmp_path / "d.csv"))
    model = train(data, 1011, 1, penalty=0.0)
    row = [0, 0, ONE, -ONE // 2]
    assert predict_int(model, row[2:]) == pytest.approx([ONE // 2 + ONE // 8, -ONE // 2], abs=ONE // 100)
    m = model["card"]["metrics"]
    assert m["test_mean_error"] < m["test_baseline_mean_error"] / 10
    assert m["test_coverage_q90"] >= 0.8
    assert model["card"]["label"] == LABEL
    assert model["card"]["data_snapshot"] == data.snapshot
    assert train(data, 1011, 1, penalty=0.0) == model, "deterministic"


def test_conformal_bound_is_the_finite_sample_quantile() -> None:
    assert conformal_bound(list(range(1, 10))) == 9
    assert conformal_bound(list(range(1, 101))) == 91
    assert conformal_bound([0, 0]) == 1


def test_the_parity_fixture_matches_the_integer_path() -> None:
    fixture: dict[str, Any] = json.loads((DATA / "parity.json").read_text())
    model = fixture["model"]
    for f, d, p, e in zip(
        fixture["features"], fixture["descriptors"], fixture["predictions"], fixture["errors"], strict=True
    ):
        assert predict_int(model, f) == p
        assert error_int(model, f, d) == e
