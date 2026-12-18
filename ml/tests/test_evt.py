"""Extreme-value statistics: parameter recovery, interval coverage, refusals, return periods, CLI."""

from __future__ import annotations

import io
import json
import math
import random
from pathlib import Path

import pytest

from swanomaly_ml import evt
from swanomaly_ml.__main__ import main


def gpd_sample(n: int, sigma: float, xi: float, seed: int) -> list[float]:
    rng = random.Random(seed)
    return [evt.gpd_quantile_excess(1.0 - rng.random(), sigma, xi) for _ in range(n)]


def fitted(f: evt.GpdFit | evt.Refusal) -> evt.GpdFit:
    assert isinstance(f, evt.GpdFit), f
    return f


@pytest.mark.parametrize(("xi", "seed"), [(0.0, 1), (0.3, 2), (-0.3, 3)])
def test_gpd_recovers_known_parameters(xi: float, seed: int) -> None:
    """Exponential, Pareto-type and bounded tails; 2000 excesses give a shape error near 0.03."""
    f = fitted(evt.fit_gpd(gpd_sample(2000, 1.5, xi, seed), 0.0, bootstrap=19))
    assert abs(f.xi - xi) < 0.1
    assert abs(f.sigma / 1.5 - 1.0) < 0.1
    assert f.xi_interval.lower < f.xi < f.xi_interval.upper
    assert f.gof.p_value is not None and f.gof.p_value > evt.GOF_ALPHA
    assert f.pwm is not None and abs(f.pwm[1] - xi) < 0.12


def test_grimshaw_maximum_beats_nearby_points() -> None:
    ys = gpd_sample(500, 2.0, 0.2, 9)
    f = fitted(evt.fit_gpd(ys, 0.0, bootstrap=0))
    t = evt._tail(ys)
    for ds in (-0.01, 0.01):
        for dx in (-0.01, 0.01):
            assert evt._gpd_ll(f.sigma * (1 + ds), f.xi + dx, t) <= f.loglik


def test_xi_profile_interval_coverage() -> None:
    """200 replications of 150 excesses from GPD(1, 0.2): the 95 % profile interval for xi must
    cover the truth in 91-99 % of them (+/- about 3 binomial standard deviations of 1.5 %)."""
    rng = random.Random(2024)
    covered = 0
    for _ in range(200):
        ys = [evt.gpd_quantile_excess(1.0 - rng.random(), 1.0, 0.2) for _ in range(150)]
        f = fitted(evt.fit_gpd(ys, 0.0, bootstrap=0, xi_range=evt.XI_SEARCH))
        covered += f.xi_interval.lower <= 0.2 <= f.xi_interval.upper
    assert 0.91 <= covered / 200 <= 0.99


def test_return_period_and_level_of_an_exponential_tail() -> None:
    """P(X > x) = exp(-x): the period of x = 7 is e^7 attempts, the 1000-attempt level ln 1000."""
    rng = random.Random(11)
    xs = [rng.expovariate(1.0) for _ in range(6000)]
    f = fitted(evt.fit_gpd(xs, evt.threshold_at_quantile(xs, 0.95), bootstrap=19))
    assert abs(f.rate.estimate - 0.05) < 1e-3 and f.rate.lower < 0.05 < f.rate.upper
    rp = evt.return_period(f, 7.0, attempts_per_day=100.0)
    assert isinstance(rp, evt.ReturnPeriod) and rp.method == "gpd-profile"
    assert rp.attempts.lower < math.exp(7.0) < rp.attempts.upper
    assert rp.days is not None and rp.days.estimate == pytest.approx(rp.attempts.estimate / 100.0)
    rl = evt.return_level(f, 1000.0)
    assert isinstance(rl, evt.ReturnLevel)
    assert rl.level.lower < math.log(1000.0) < rl.level.upper
    back = evt.return_period(f, rl.level.estimate)
    assert isinstance(back, evt.ReturnPeriod)
    assert back.attempts.estimate == pytest.approx(1000.0, rel=1e-6)
    # Inverse consistency of the intervals: the period interval of the 1000-attempt level holds 1000.
    assert back.attempts.lower < 1000.0 < back.attempts.upper


def test_return_period_below_threshold_is_empirical() -> None:
    xs = [float(i) for i in range(1000)]
    f = fitted(evt.fit_gpd(xs, evt.threshold_at_quantile(xs, 0.9), bootstrap=0, xi_range=evt.XI_SEARCH))
    rp = evt.return_period(f, 499.5)
    assert isinstance(rp, evt.ReturnPeriod) and rp.method == "empirical-wilson"
    assert rp.probability.estimate == pytest.approx(0.5)
    assert rp.attempts.lower < 2.0 < rp.attempts.upper
    assert isinstance(evt.return_level(f, 5.0), evt.Refusal)


def test_value_beyond_the_bounded_tail_has_infinite_period() -> None:
    rng = random.Random(4)
    xs = [rng.random() for _ in range(4000)]  # uniform: GPD tail with xi = -1 would be exact
    f = fitted(evt.fit_gpd(xs, evt.threshold_at_quantile(xs, 0.9), bootstrap=0, xi_range=evt.XI_SEARCH))
    rp = evt.return_period(f, 5.0)
    assert isinstance(rp, evt.ReturnPeriod)
    assert rp.attempts.estimate == math.inf and rp.attempts.upper == math.inf
    assert rp.to_json()["attempts"]["estimate"] is None


def test_refusals_are_typed_and_carry_no_data() -> None:
    secret = 123.456789
    cases = [
        (evt.fit_gpd([], 0.0), evt.RefusalReason.INVALID_INPUT),
        (evt.fit_gpd([secret] * 200, 0.0), evt.RefusalReason.DEGENERATE_DATA),
        (evt.fit_gpd([secret, math.nan], 0.0), evt.RefusalReason.INVALID_INPUT),
        (evt.fit_gpd([secret + i for i in range(20)], secret), evt.RefusalReason.TOO_FEW_EXCEEDANCES),
        (evt.fit_gpd([secret] * 100 + [secret + 1.0] * 100, secret - 1), evt.RefusalReason.DEGENERATE_DATA),
        (evt.fit_gpd(gpd_sample(500, secret, 1.5, 5), 0.0, bootstrap=0), evt.RefusalReason.SHAPE_OUT_OF_RANGE),
        (evt.fit_gpd(gpd_sample(500, 1.0, 0.1, 5), 0.0, level=1.5), evt.RefusalReason.INVALID_INPUT),
        (evt.fit_gev([secret + i % 7 for i in range(10)]), evt.RefusalReason.TOO_FEW_EXCEEDANCES),
    ]
    for got, reason in cases:
        assert isinstance(got, evt.Refusal)
        assert got.reason is reason
        assert "123.45" not in got.detail
        assert json.loads(json.dumps(got.to_json()))["refused"]["reason"] == reason.value


def test_poor_fit_is_refused() -> None:
    """Two separated clusters are no GPD: the bootstrap Anderson-Darling test rejects them."""
    rng = random.Random(3)
    ys = [rng.random() for _ in range(200)] + [10.0 + rng.random() for _ in range(200)]
    got = evt.fit_gpd(ys, 0.0, bootstrap=99, xi_range=evt.XI_SEARCH)
    assert isinstance(got, evt.Refusal) and got.reason is evt.RefusalReason.POOR_FIT


def test_samples_stay_out_of_repr() -> None:
    f = fitted(evt.fit_gpd(gpd_sample(200, 1.0, 0.1, 6), 0.0, bootstrap=0))
    assert "excesses" not in repr(f) and "samples_sorted" not in repr(f)


def test_threshold_diagnostics() -> None:
    """Exponential data: mean excess near 1 and shape near 0 at every threshold."""
    rng = random.Random(8)
    xs = [rng.expovariate(1.0) for _ in range(5000)]
    qs = [0.8, 0.9, 0.95, 0.99]
    mrl = evt.mean_residual_life(xs, qs)
    assert [p.quantile for p in mrl] == qs
    u = evt.threshold_at_quantile(xs, 0.9)
    excess = [x - u for x in xs if x > u]
    assert mrl[1].exceedances == len(excess) and mrl[1].mean_excess.estimate == pytest.approx(sum(excess) / len(excess))
    # Within about four standard errors of 1 (the half-width is 1.96 of them): the curves overlap
    # across thresholds, so they are not independent checks.
    assert all(abs(p.mean_excess.estimate - 1.0) < 2.1 * (p.mean_excess.upper - p.mean_excess.estimate) for p in mrl)
    stab = evt.parameter_stability(xs, qs)
    direct = fitted(evt.fit_gpd(xs, u, bootstrap=0, xi_range=evt.XI_SEARCH))
    assert stab[1].modified_scale == pytest.approx(direct.sigma - direct.xi * u)
    assert all(p.xi is not None and p.xi.lower < p.xi.estimate < p.xi.upper and abs(p.xi.estimate) < 0.3 for p in stab)
    tiny = evt.parameter_stability(xs[:100], [0.99])
    assert tiny[0].refusal is evt.RefusalReason.TOO_FEW_EXCEEDANCES


def test_gev_recovers_known_parameters() -> None:
    rng = random.Random(12)
    mx = [evt._gev_draw(rng, 10.0, 2.0, 0.1) for _ in range(400)]
    g = evt.fit_gev(mx, bootstrap=19)
    assert isinstance(g, evt.GevFit)
    assert abs(g.mu - 10.0) < 0.4 and abs(g.sigma / 2.0 - 1.0) < 0.12 and abs(g.xi - 0.1) < 0.12
    assert g.xi_interval.lower < 0.1 < g.xi_interval.upper
    true_level = 10.0 + 2.0 * math.expm1(-0.1 * math.log(-math.log1p(-0.01))) / 0.1
    lv = evt.gev_return_level(g, 100.0)
    assert isinstance(lv, evt.Interval) and lv.lower < true_level < lv.upper
    rp = evt.gev_return_period(g, lv.estimate)
    assert isinstance(rp, evt.GevReturnPeriod)
    assert rp.blocks.estimate == pytest.approx(100.0, rel=1e-6)
    assert rp.blocks.lower < 100.0 < rp.blocks.upper


def test_block_maxima() -> None:
    assert evt.block_maxima([1.0, 5.0, 2.0, 3.0, 9.0], 2) == [5.0, 3.0]
    with pytest.raises(ValueError, match="block size"):
        evt.block_maxima([1.0], 0)


def brain_csv(path: Path, n: int, seed: int) -> Path:
    """A brain-dataset style file: S in Q32.32 from Exp(1), one feature and one dim in Q16.16."""
    rng = random.Random(seed)
    lines = ["index,s,f0,d0"]
    for i in range(n):
        s = rng.expovariate(1.0)
        lines.append(f"{i},{round(s * 2**32)},{rng.randint(0, 1 << 16)},{rng.randint(-(1 << 16), 1 << 16)}")
    path.write_text("\n".join(lines) + "\n")
    return path


def test_cli_round_trip(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    csv = brain_csv(tmp_path / "samples.csv", 4000, 21)
    args = ["evt", "--input", str(csv), "--column", "s", "--threshold-quantile", "0.95", "--value", "7"]
    args += ["--attempts-per-day", "100", "--return-attempts", "1000", "--block-size", "50", "--bootstrap", "19"]
    args += ["--diagnostic-quantiles", "0.9", "0.95"]
    main(args)
    out = json.loads(capsys.readouterr().out)
    assert out["format"] == evt.FORMAT and out["input"]["scale"] == 2.0**32 and out["input"]["samples"] == 4000
    gpd = out["gpd"]
    assert gpd["exceedances"] == 200 and abs(gpd["xi"]) < 0.25
    rp = out["return_period"]
    assert rp["attempts"]["lower"] < math.exp(7.0) < rp["attempts"]["upper"]
    assert rp["days"]["estimate"] == pytest.approx(rp["attempts"]["estimate"] / 100.0)
    lv = out["return_levels"][0]["level"]
    assert lv["lower"] < math.log(1000.0) < lv["upper"]
    assert out["gev"]["blocks"] == 80 and "gev_return_period" in out
    assert len(out["diagnostics"]["parameter_stability"]) == 2
    assert out["label"] == evt.LABEL


def test_cli_refusal_exit_code_and_privacy(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    csv = tmp_path / "flat.csv"
    csv.write_text("index,s\n" + "".join(f"{i},987654321\n" for i in range(100)))
    with pytest.raises(SystemExit) as exc:
        main(["evt", "--input", str(csv), "--value", "1"])
    assert exc.value.code == 3
    text = capsys.readouterr().out
    assert json.loads(text)["gpd"]["refused"]["reason"] == "degenerate_data"
    assert "987654321" not in text
    bad = tmp_path / "bad.csv"
    bad.write_text("index,s\n0,12345\n1,secret-cell\n")
    with pytest.raises(SystemExit):
        main(["evt", "--input", str(bad)])
    err = capsys.readouterr().err
    assert "line 3" in err and "secret-cell" not in err


BIT = 1 << 16


def archive_csv(path: Path, rows: list[tuple[int, int, int, int]]) -> Path:
    """A share-archive export: (s raw, seal level, level, calibration) per row, one descriptor."""
    lines = ["index,s,seal_level,level,tail,calibration,d0"]
    for i, (s, seal, level, calib) in enumerate(rows, start=1):
        lines.append(f"{i},{s},{seal},{level},0,{calib},0")
    path.write_text("\n".join(lines) + "\n")
    return path


def test_the_seal_level_filter_keeps_one_common_level() -> None:
    header = ["index", "s", "seal_level", "level", "tail", "calibration", "d0"]
    cases = [
        (4 * BIT, 4 * BIT, 0),  # share sealed at 4 bits
        (4 * BIT, 9 * BIT, 0),  # share sealed at 4 bits that reached 9
        (8 * BIT, 8 * BIT, 0),  # shares sealed at 8 bits
        (8 * BIT, 10 * BIT, 0),
        (8 * BIT, 12 * BIT, 0),
        (4 * BIT, 3 * BIT, 1),  # calibration run below the curve
        (4 * BIT, 8 * BIT, 1),  # calibration run that reached 8 bits
    ]
    rows = [[str(i), "0", str(seal), str(level), "0", str(calib), "0"] for i, (seal, level, calib) in enumerate(cases)]
    # At 8 bits: the three 8-bit shares, the 4-bit share that reached 9 and the calibration run
    # that reached 8 (5 rows); at 4 bits only 3 rows; calibration runs alone, 2.
    kept, info = evt.level_filter(header, rows)
    assert info == {"common_level": 8 * BIT, "rows": 7, "kept": 5}
    assert kept == [1, 2, 3, 4, 6]
    kept, info = evt.level_filter(header, rows, "none")
    assert (kept, info["common_level"]) == ([5, 6], None)
    kept, info = evt.level_filter(header, rows, str(4 * BIT))
    assert kept == [0, 1, 6] and info["kept"] == 3
    with pytest.raises(ValueError, match="common level"):
        evt.level_filter(header, rows, "high")
    bad = [r.copy() for r in rows]
    bad[0][5] = "7"
    with pytest.raises(ValueError, match="calibration column"):
        evt.level_filter(header, bad)


def test_archive_exports_are_filtered_and_the_value_comes_from_stdin(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    rng = random.Random(5)
    rows = [(round(rng.expovariate(1.0) * 2**32), 4 * BIT, 4 * BIT, 1) for _ in range(3000)]
    rows += [(123_456_789_012, 8 * BIT, 8 * BIT, 0)] * 3
    csv = archive_csv(tmp_path / "archive.csv", rows)
    col = evt.read_column(csv, "s")
    assert col.level_filter == {"common_level": None, "rows": 3003, "kept": 3000}
    assert len(col.values) == 3000 and "123456789012" not in repr(col)
    monkeypatch.setattr("sys.stdin", io.StringIO("6.5\n"))
    main(["evt", "--input", str(csv), "--threshold-quantile", "0.98", "--value", "-", "--bootstrap", "19"])
    out = json.loads(capsys.readouterr().out)
    assert out["input"]["level_filter"] == {"common_level": None, "rows": 3003, "kept": 3000}
    assert out["input"]["samples"] == 3000
    assert out["return_period"]["attempts"]["lower"] < math.exp(6.5) < out["return_period"]["attempts"]["upper"]
    # A value that is not a number is refused without being echoed.
    monkeypatch.setattr("sys.stdin", io.StringIO("secret-value\n"))
    with pytest.raises(SystemExit):
        main(["evt", "--input", str(csv), "--value", "-"])
    assert "secret-value" not in capsys.readouterr().err
