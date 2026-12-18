"""``python -m swanomaly_ml train|parity|evt``: trains a Brain v1 model, writes a parity fixture or
fits extreme-value models to one column of a dataset (see :mod:`swanomaly_ml.evt`)."""

from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

from swanomaly_ml import evt
from swanomaly_ml.linear import parity_fixture, read_dataset, train


def _value(text: str) -> float | str:
    """``--value``: a number, or ``-`` to read it from standard input (keeps it off the command
    line, where other local users could see it)."""
    if text == "-":
        return text
    return float(text)


def _read_value(p: argparse.ArgumentParser, value: float | str | None) -> float | None:
    if value != "-":
        return value if value is None else float(value)
    try:
        v = float(sys.stdin.readline().strip())
    except ValueError:
        p.error("the value on standard input is not a number")
    if not math.isfinite(v):
        p.error("the value on standard input is not finite")
    return v


def main(argv: list[str] | None = None) -> None:
    p = argparse.ArgumentParser(prog="swanomaly_ml")
    sub = p.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("train", help="train a linear surprise model")
    t.add_argument("--dataset", type=Path, required=True)
    t.add_argument("--table", type=int, required=True)
    t.add_argument("--version", type=int, default=1)
    t.add_argument("--ridge", type=float, default=1.0)
    t.add_argument("--out", type=Path, required=True)
    f = sub.add_parser("parity", help="write a Python/Rust parity fixture")
    f.add_argument("--model", type=Path, required=True)
    f.add_argument("--dataset", type=Path, required=True)
    f.add_argument("--rows", type=int, default=8)
    f.add_argument("--out", type=Path, required=True)
    e = sub.add_parser("evt", help="GPD/GEV fits and return periods for one column (prints JSON)")
    e.add_argument("--input", type=Path, required=True, help="CSV, e.g. written by brain-dataset")
    e.add_argument("--column", default="s")
    e.add_argument("--scale", type=float, default=None, help="fixed-point divisor (default: 2^32 for s, 2^16 else)")
    e.add_argument("--threshold-quantile", type=float, default=0.99)
    e.add_argument("--value", type=_value, default=None, help="observed value, in decoded units ('-': stdin)")
    e.add_argument(
        "--common-level",
        default="auto",
        help="share-archive exports: common calibrated level in bit units, 'auto' or 'none' (calibration runs only)",
    )
    e.add_argument("--attempts-per-day", type=float, default=None)
    e.add_argument("--return-attempts", type=float, nargs="*", default=[])
    e.add_argument("--block-size", type=int, default=None, help="also fit a GEV to maxima of blocks of this size")
    e.add_argument("--level", type=float, default=evt.LEVEL)
    e.add_argument("--min-exceedances", type=int, default=evt.MIN_EXCEEDANCES)
    e.add_argument("--xi-min", type=float, default=evt.XI_SANE[0])
    e.add_argument("--xi-max", type=float, default=evt.XI_SANE[1])
    e.add_argument("--bootstrap", type=int, default=evt.BOOTSTRAP)
    e.add_argument("--seed", type=int, default=0)
    e.add_argument("--diagnostic-quantiles", type=float, nargs="*", default=list(evt.DIAGNOSTIC_QUANTILES))
    a = p.parse_args(argv)
    if a.cmd == "evt":
        value = _read_value(p, a.value)
        try:
            col = evt.read_column(a.input, a.column, a.scale, a.common_level)
        except (OSError, ValueError) as err:
            p.error(str(err))
        if a.block_size is not None and a.block_size < 1:
            p.error("the block size must be at least 1")
        result, refused = evt.analyse(
            col,
            threshold_quantile=a.threshold_quantile,
            value=value,
            attempts_per_day=a.attempts_per_day,
            return_attempts=a.return_attempts,
            block_size=a.block_size,
            level=a.level,
            min_exceedances=a.min_exceedances,
            xi_range=(a.xi_min, a.xi_max),
            bootstrap=a.bootstrap,
            seed=a.seed,
            diagnostic_quantiles=a.diagnostic_quantiles,
        )
        print(json.dumps(result, indent=1))
        if refused:
            raise SystemExit(3)
    elif a.cmd == "train":
        model = train(read_dataset(a.dataset), a.table, a.version, a.ridge)
        a.out.write_text(json.dumps(model, indent=1) + "\n")
        m = model["card"]["metrics"]
        print(
            f"brain model: rows {model['card']['rows']}, test error {m['test_mean_error']:.4f} "
            f"(baseline {m['test_baseline_mean_error']:.4f}), q90 {m['conformal_q90']:.4f}, "
            f"test coverage {m['test_coverage_q90']:.3f}, grey-swan error {m['grey_swan_mean_error']:.4f} "
            f"coverage {m['grey_swan_coverage_q90']:.3f}"
        )
    else:
        model = json.loads(a.model.read_text())
        fixture = parity_fixture(model, read_dataset(a.dataset), a.rows)
        a.out.write_text(json.dumps(fixture) + "\n")


if __name__ == "__main__":
    main()
