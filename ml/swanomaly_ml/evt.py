"""Extreme-value statistics for the operator tooling (master brief section 4, item 2).

Per table and metric, a generalised Pareto (GPD) tail above a threshold and a generalised extreme
value (GEV) model of block maxima are fitted by maximum likelihood, and an observed value gets a
return period (expected attempts, or days, between exceedances) with a profile-likelihood
confidence interval. A fit that cannot be trusted comes back as a typed :class:`Refusal`.

Privacy: this module runs on private servers only and never feeds consensus. Errors and refusals
say what is wrong (counts, settings), never sample values, and the dataclasses that hold samples
keep them out of ``repr``. Standard library only.

References (DOIs checked against Crossref, the ISBN against Open Library, on 2026-11-24):

- [Coles2001] S. Coles, An Introduction to Statistical Modeling of Extreme Values, Springer Series
  in Statistics, Springer, 2001. ISBN 978-1-85233-459-8, doi:10.1007/978-1-4471-3675-0.
  GPD and GEV likelihoods, return levels, profile likelihood, the point-process link between the
  exceedance rate and the GPD tail, mean residual life and parameter stability diagnostics.
- [Grimshaw1993] S. D. Grimshaw, Computing maximum likelihood estimates for the generalized Pareto
  distribution, Technometrics 35(2):185-191, 1993. doi:10.1080/00401706.1993.10485040.
- [HoskingWallis1987] J. R. M. Hosking, J. R. Wallis, Parameter and quantile estimation for the
  generalized Pareto distribution, Technometrics 29(3):339-349, 1987.
  doi:10.1080/00401706.1987.10488243.
- [Smith1985] R. L. Smith, Maximum likelihood estimation in a class of nonregular cases,
  Biometrika 72(1):67-90, 1985. doi:10.1093/biomet/72.1.67.
- [NelderMead1965] J. A. Nelder, R. Mead, A simplex method for function minimization, The Computer
  Journal 7(4):308-313, 1965. doi:10.1093/comjnl/7.4.308.
- [Kiefer1953] J. Kiefer, Sequential minimax search for a maximum, Proceedings of the American
  Mathematical Society 4(3):502-506, 1953. doi:10.1090/S0002-9939-1953-0055639-3.
- [Wilson1927] E. B. Wilson, Probable inference, the law of succession, and statistical inference,
  Journal of the American Statistical Association 22(158):209-212, 1927.
  doi:10.1080/01621459.1927.10502953.
- [AndersonDarling1954] T. W. Anderson, D. A. Darling, A test of goodness of fit, Journal of the
  American Statistical Association 49(268):765-769, 1954. doi:10.1080/01621459.1954.10501232.
- [ChoulakianStephens2001] V. Choulakian, M. A. Stephens, Goodness-of-fit tests for the
  generalized Pareto distribution, Technometrics 43(4):478-484, 2001.
  doi:10.1198/00401700152672573.
- [Stute1993] W. Stute, W. Gonzales Manteiga, M. Presedo Quindimil, Bootstrap based
  goodness-of-fit-tests, Metrika 40(1):243-256, 1993. doi:10.1007/BF02613687.
"""

from __future__ import annotations

import bisect
import hashlib
import math
import random
import statistics
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from enum import StrEnum
from pathlib import Path
from typing import Any

FORMAT = "swanomaly-evt/1"
LABEL = "Simulation-based insight. Not a real-world forecast."
#: Shape values the likelihood is searched over. Below -1 the GPD and GEV likelihoods are unbounded
#: [Smith1985], so the search stops there; the upper edge excludes absurdly heavy tails.
XI_SEARCH = (-1.0, 2.0)
#: Shape values a fit is accepted with. Maximum likelihood is regular for xi > -1/2 [Smith1985];
#: above 1 the tail has no mean, which no bounded simulator metric should show.
XI_SANE = (-0.5, 1.0)
MIN_EXCEEDANCES = 30
MIN_BLOCKS = 20
MIN_DISTINCT = 3
BOOTSTRAP = 99
GOF_ALPHA = 0.01
LEVEL = 0.95
DIAGNOSTIC_QUANTILES = (0.90, 0.95, 0.975, 0.99, 0.995)
_EXP_EPS = 1e-9
_LOG_TINY = -745.0
_EULER_GAMMA = 0.5772156649015329


class RefusalReason(StrEnum):
    INVALID_INPUT = "invalid_input"
    TOO_FEW_EXCEEDANCES = "too_few_exceedances"
    DEGENERATE_DATA = "degenerate_data"
    OPTIMISER_FAILURE = "optimiser_failure"
    SHAPE_OUT_OF_RANGE = "shape_out_of_range"
    POOR_FIT = "poor_fit"


@dataclass(frozen=True)
class Refusal:
    """A fit or query the module will not answer. ``detail`` never carries sample values."""

    reason: RefusalReason
    detail: str

    def to_json(self) -> dict[str, Any]:
        return {"refused": {"reason": self.reason.value, "detail": self.detail}}


def _num(v: float) -> float | None:
    """JSON has no infinity: an unbounded end is written as null."""
    return v if math.isfinite(v) else None


@dataclass(frozen=True)
class Interval:
    """A point estimate with a confidence interval; ``inf`` marks an unbounded end."""

    estimate: float
    lower: float
    upper: float

    def to_json(self) -> dict[str, float | None]:
        return {"estimate": _num(self.estimate), "lower": _num(self.lower), "upper": _num(self.upper)}

    def scaled(self, factor: float) -> Interval:
        return Interval(self.estimate * factor, self.lower * factor, self.upper * factor)


@dataclass(frozen=True)
class GoodnessOfFit:
    """Anderson-Darling statistic of the fitted model and its parametric-bootstrap p-value."""

    statistic: float
    p_value: float | None
    replicates: int

    def to_json(self) -> dict[str, Any]:
        return {
            "test": "anderson_darling",
            "statistic": _num(self.statistic),
            "p_value": self.p_value,
            "replicates": self.replicates,
        }


# ---------------------------------------------------------------------------------------------
# Numerical tools


def chi2_1_quantile(level: float) -> float:
    """Quantile of the chi-square distribution with one degree of freedom (square of a normal one)."""
    z = statistics.NormalDist().inv_cdf(0.5 + level / 2.0)
    return z * z


def golden_max(
    f: Callable[[float], float], a: float, b: float, tol: float = 1e-11, max_iter: int = 200
) -> tuple[float, float]:
    """Maximum of a unimodal ``f`` on ``[a, b]`` by golden-section search [Kiefer1953]."""
    inv = (math.sqrt(5.0) - 1.0) / 2.0
    c, d = b - inv * (b - a), a + inv * (b - a)
    fc, fd = f(c), f(d)
    for _ in range(max_iter):
        if abs(b - a) <= tol * max(abs(a), abs(b), 1e-300):
            break
        if fc >= fd:
            b, d, fd = d, c, fc
            c = b - inv * (b - a)
            fc = f(c)
        else:
            a, c, fc = c, d, fd
            d = a + inv * (b - a)
            fd = f(d)
    return (c, fc) if fc >= fd else (d, fd)


def nelder_mead(
    f: Callable[[list[float]], float],
    x0: Sequence[float],
    step: Sequence[float],
    ftol: float = 1e-11,
    xtol: float = 1e-9,
    max_eval: int = 1500,
) -> tuple[list[float], float]:
    """Minimum of ``f`` by the simplex method of [NelderMead1965].

    Standard coefficients (reflection 1, expansion 2, contraction 1/2, shrink 1/2); infeasible
    points return ``inf``. The search restarts once from the best vertex, which guards against a
    simplex that collapsed before reaching the optimum.
    """
    n = len(x0)
    best_x, best_f = list(x0), f(list(x0))
    if not math.isfinite(best_f):
        return best_x, math.inf
    for _ in range(2):
        pts = [best_x] + [[xj + (step[i] if j == i else 0.0) for j, xj in enumerate(best_x)] for i in range(n)]
        vals = [best_f] + [f(p) for p in pts[1:]]
        evals = n
        while evals < max_eval:
            order = sorted(range(n + 1), key=vals.__getitem__)
            pts, vals = [pts[i] for i in order], [vals[i] for i in order]
            spread = max(abs(p[j] - pts[0][j]) for p in pts[1:] for j in range(n))
            size = 1.0 + max(abs(v) for v in pts[0])
            if vals[-1] - vals[0] <= ftol * (1.0 + abs(vals[0])) and spread <= xtol * size:
                break
            centroid = [sum(p[j] for p in pts[:-1]) / n for j in range(n)]
            worst = pts[-1]

            def along(t: float, c: list[float] = centroid, w: list[float] = worst) -> list[float]:
                return [cj + t * (cj - wj) for cj, wj in zip(c, w, strict=True)]

            xr = along(1.0)
            fr = f(xr)
            evals += 1
            if fr < vals[0]:
                xe = along(2.0)
                fe = f(xe)
                evals += 1
                pts[-1], vals[-1] = (xe, fe) if fe < fr else (xr, fr)
            elif fr < vals[-2]:
                pts[-1], vals[-1] = xr, fr
            else:
                xc = along(0.5 if fr < vals[-1] else -0.5)
                fc = f(xc)
                evals += 1
                if fc < min(fr, vals[-1]):
                    pts[-1], vals[-1] = xc, fc
                else:
                    pts = [pts[0]] + [[b + 0.5 * (q - b) for b, q in zip(pts[0], p, strict=True)] for p in pts[1:]]
                    vals = [vals[0]] + [f(p) for p in pts[1:]]
                    evals += n
        i = min(range(n + 1), key=vals.__getitem__)
        best_x, best_f = pts[i], vals[i]
    return best_x, best_f


def _bound(
    dev: Callable[[float], float],
    center: float,
    sign: float,
    step: float,
    limit: float,
    crit: float,
    tol: float,
    max_steps: int = 200,
) -> float:
    """End of a profile-likelihood interval: where the deviance crosses ``crit`` going from
    ``center`` in direction ``sign``. Returns ``limit`` when the deviance stays below ``crit``
    up to the edge of the domain (an unbounded or domain-clipped end)."""
    inside = center
    outside: float | None = None
    for _ in range(max_steps):
        cand = inside + sign * step
        if sign * (cand - limit) >= 0.0:
            if abs(limit - inside) <= tol:
                return limit
            cand = 0.5 * (inside + limit)
        else:
            step *= 2.0
        if not dev(cand) <= crit:
            outside = cand
            break
        inside = cand
    if outside is None:
        return limit
    while abs(outside - inside) > tol:
        mid = 0.5 * (inside + outside)
        if dev(mid) <= crit:
            inside = mid
        else:
            outside = mid
    return 0.5 * (inside + outside)


def _log_expit(a: float) -> tuple[float, float]:
    """``(log p, log(1 - p))`` for ``p = 1 / (1 + exp(-a))``, without overflow."""
    if a >= 0.0:
        e = math.exp(-a)
        return -math.log1p(e), -a - math.log1p(e)
    e = math.exp(a)
    return a - math.log1p(e), -math.log1p(e)


def _logit(p: float) -> float:
    return math.log(p) - math.log1p(-p)


def wilson_interval(k: int, n: int, level: float = LEVEL) -> Interval:
    """Binomial proportion ``k / n`` with the score interval of [Wilson1927]."""
    z = statistics.NormalDist().inv_cdf(0.5 + level / 2.0)
    p, z2 = k / n, z * z
    centre = (p + z2 / (2 * n)) / (1 + z2 / n)
    half = z * math.sqrt(p * (1 - p) / n + z2 / (4 * n * n)) / (1 + z2 / n)
    return Interval(p, max(0.0, centre - half), min(1.0, centre + half))


def anderson_darling(log_cdf: Sequence[float], log_sf: Sequence[float]) -> float:
    """Anderson-Darling statistic [AndersonDarling1954] from the fitted log CDF and log survival
    values of a sample sorted in increasing order."""
    n = len(log_cdf)
    lf = [max(v, _LOG_TINY) for v in log_cdf]
    ls = [max(v, _LOG_TINY) for v in log_sf]
    s = sum((2 * i + 1) * (lf[i] + ls[n - 1 - i]) for i in range(n))
    return -n - s / n


def _check_samples(samples: Sequence[float], what: str) -> Refusal | None:
    if len(samples) == 0:
        return Refusal(RefusalReason.INVALID_INPUT, f"no {what}")
    if not all(math.isfinite(x) for x in samples):
        return Refusal(RefusalReason.INVALID_INPUT, f"the {what} contain a non-finite value")
    if min(samples) == max(samples):
        return Refusal(RefusalReason.DEGENERATE_DATA, f"all {what} are equal")
    return None


def _check_level(level: float) -> Refusal | None:
    if not 0.0 < level < 1.0:
        return Refusal(RefusalReason.INVALID_INPUT, "the confidence level must lie strictly between 0 and 1")
    return None


# ---------------------------------------------------------------------------------------------
# Generalised Pareto tail


@dataclass(frozen=True)
class _Tail:
    ys: tuple[float, ...] = field(repr=False)
    n: int
    ymax: float
    mean: float


def _tail(ys: Sequence[float]) -> _Tail:
    return _Tail(tuple(ys), len(ys), max(ys), sum(ys) / len(ys))


def _gpd_ll(sigma: float, xi: float, t: _Tail) -> float:
    """GPD log-likelihood of the excesses [Coles2001, ch. 4]; the exponential case for xi -> 0."""
    if not sigma > 0.0:
        return -math.inf
    if abs(xi) < _EXP_EPS:
        return -t.n * math.log(sigma) - t.n * t.mean / sigma
    r = xi / sigma
    if r * t.ymax <= -1.0:
        return -math.inf
    s = sum([math.log1p(r * y) for y in t.ys])
    return -t.n * math.log(sigma) - (1.0 + 1.0 / xi) * s


def _gpd_logsf(y: float, sigma: float, xi: float) -> float:
    """log P(Y > y) for a GPD excess."""
    if abs(xi) < _EXP_EPS:
        return -y / sigma
    a = xi * y / sigma
    return -math.inf if a <= -1.0 else -math.log1p(a) / xi


def gpd_quantile_excess(p_exceed: float, sigma: float, xi: float) -> float:
    """Excess ``y`` with ``P(Y > y) = p_exceed`` for a GPD."""
    if abs(xi) < _EXP_EPS:
        return -sigma * math.log(p_exceed)
    return sigma * math.expm1(-xi * math.log(p_exceed)) / xi


def _grimshaw(t: _Tail) -> tuple[float, float, float] | None:
    """Maximum-likelihood ``(loglik, sigma, xi)`` by the one-dimensional reduction of
    [Grimshaw1993]: with ``theta = xi / sigma`` the likelihood equations give
    ``xi(theta) = mean(log(1 + theta y))`` in closed form, leaving the profile
    ``-n log(xi / theta) - n (1 + xi)`` in theta alone. The profile is scanned on a grid over
    ``(-1 / max y, inf)`` (theta = 0 is the exponential case), restricted to shapes in
    :data:`XI_SEARCH` (``xi(theta)`` increases with theta), then refined by golden section."""
    lo, hi = XI_SEARCH

    def prof(theta: float) -> tuple[float, float, float]:
        if theta == 0.0:
            return -t.n * math.log(t.mean) - t.n, t.mean, 0.0
        if theta * t.ymax <= -1.0:
            return -math.inf, math.nan, math.nan
        xi = sum([math.log1p(theta * y) for y in t.ys]) / t.n
        if not lo <= xi <= hi or xi == 0.0:
            return -math.inf, xi, xi
        sigma = xi / theta
        return -t.n * math.log(sigma) - t.n * (1.0 + xi), sigma, xi

    pts = [(0.0, prof(0.0)[0])]
    for k in range(-28, 57):
        theta = -1.0 / (1.0 + math.exp(-0.5 * k)) / t.ymax
        ll = prof(theta)[0]
        if ll == -math.inf:
            break
        pts.append((theta, ll))
    for k in range(-30, 31):
        theta = 10.0 ** (0.2 * k) / t.mean
        ll = prof(theta)[0]
        if ll == -math.inf:
            break
        pts.append((theta, ll))
    pts.sort()
    i = max(range(len(pts)), key=lambda j: pts[j][1])
    if not math.isfinite(pts[i][1]):
        return None
    a, b = pts[max(0, i - 1)][0], pts[min(len(pts) - 1, i + 1)][0]
    theta, ll = golden_max(lambda th: prof(th)[0], a, b) if a < b else (pts[i][0], pts[i][1])
    if ll < pts[i][1]:
        theta = pts[i][0]
    out = prof(theta)
    return out if math.isfinite(out[0]) else None


def gpd_pwm(ys: Sequence[float]) -> tuple[float, float] | None:
    """Probability-weighted-moment estimate ``(sigma, xi)`` of [HoskingWallis1987].

    With ``a_s = E[Y (1 - F(Y))^s] = sigma / ((s + 1)(s + 1 - xi))``, ``xi = 2 - a0 / (a0 - 2 a1)``
    and ``sigma = 2 a0 a1 / (a0 - 2 a1)``; ``a1`` is estimated with the plotting position
    ``(j - 0.35) / n``. Defined for xi < 1; returns None when the moments do not allow it.
    """
    s = sorted(ys)
    n = len(s)
    if n < 2:
        return None
    a0 = sum(s) / n
    a1 = sum((1.0 - (j + 0.65) / n) * y for j, y in enumerate(s)) / n
    d = a0 - 2.0 * a1
    if not d > 0.0:
        return None
    return 2.0 * a0 * a1 / d, 2.0 - a0 / d


def _sigma_given_xi(xi: float, t: _Tail, sigma0: float) -> tuple[float, float]:
    """Maximises the GPD likelihood over sigma for a fixed xi > -1. The log-likelihood is concave
    in log sigma there (second derivative ``-(1 + xi) sum(sigma y / (sigma + xi y)^2)``), so
    Newton steps with backtracking converge to the unique maximum."""
    if abs(xi) < _EXP_EPS:
        return t.mean, _gpd_ll(t.mean, xi, t)
    floor = max(0.0, -xi * t.ymax)
    sigma = sigma0 if sigma0 > floor * (1.0 + 1e-9) else max(2.0 * floor, t.mean)
    ll = _gpd_ll(sigma, xi, t)
    if not math.isfinite(ll):
        sigma = max(2.0 * floor, t.mean)
        ll = _gpd_ll(sigma, xi, t)
    for _ in range(100):
        a = [y / (sigma + xi * y) for y in t.ys]
        g = -t.n + (1.0 + xi) * sum(a)
        h = -(1.0 + xi) * sigma * sum([v * v for v in a])
        if abs(g) <= 1e-11 * t.n or not h < 0.0:
            break
        step, lam, moved = -g / h, 1.0, False
        while lam > 1e-12:
            cand = sigma * math.exp(lam * step)
            ll_c = _gpd_ll(cand, xi, t)
            if ll_c >= ll:
                sigma, ll, moved = cand, ll_c, True
                break
            lam *= 0.5
        if not moved or abs(lam * step) < 1e-13:
            break
    return sigma, ll


@dataclass(frozen=True)
class GpdFit:
    """Peaks-over-threshold fit: exceedance rate above ``threshold`` and GPD excess model."""

    threshold: float
    n_attempts: int
    n_exceedances: int
    sigma: float
    xi: float
    loglik: float
    xi_interval: Interval
    rate: Interval
    pwm: tuple[float, float] | None
    gof: GoodnessOfFit
    level: float
    excesses: tuple[float, ...] = field(repr=False, compare=False)
    samples_sorted: tuple[float, ...] = field(repr=False, compare=False)

    def to_json(self) -> dict[str, Any]:
        return {
            "threshold": self.threshold,
            "attempts": self.n_attempts,
            "exceedances": self.n_exceedances,
            "exceedance_rate": self.rate.to_json(),
            "sigma": self.sigma,
            "xi": self.xi,
            "xi_interval": self.xi_interval.to_json(),
            "loglik": self.loglik,
            "pwm": None if self.pwm is None else {"sigma": self.pwm[0], "xi": self.pwm[1]},
            "goodness_of_fit": self.gof.to_json(),
            "level": self.level,
        }


def threshold_at_quantile(samples: Sequence[float], q: float) -> float:
    """Empirical ``q``-quantile with linear interpolation between order statistics."""
    if not samples or not 0.0 <= q <= 1.0:
        raise ValueError("a threshold quantile needs samples and q in [0, 1]")
    s = sorted(samples)
    h = (len(s) - 1) * q
    i = math.floor(h)
    return s[i] if i + 1 >= len(s) else s[i] + (h - i) * (s[i + 1] - s[i])


def _gpd_draw(rng: random.Random, sigma: float, xi: float) -> float:
    return gpd_quantile_excess(1.0 - rng.random(), sigma, xi)


def _ad_gpd(ys: Sequence[float], sigma: float, xi: float) -> float:
    s = sorted(ys)
    lsf = [_gpd_logsf(y, sigma, xi) for y in s]
    lcdf = [math.log(-math.expm1(v)) if v < 0.0 else _LOG_TINY for v in lsf]
    return anderson_darling(lcdf, lsf)


def _gof_gpd(t: _Tail, sigma: float, xi: float, replicates: int, seed: int) -> GoodnessOfFit:
    """Anderson-Darling test of the fitted GPD on the excesses, as in [ChoulakianStephens2001],
    with the p-value from a parametric bootstrap that refits every replicate [Stute1993]
    (instead of tabulated critical values)."""
    stat = _ad_gpd(t.ys, sigma, xi)
    if replicates <= 0:
        return GoodnessOfFit(stat, None, 0)
    rng = random.Random(seed)
    above = valid = 0
    for _ in range(replicates):
        sim = [_gpd_draw(rng, sigma, xi) for _ in range(t.n)]
        g = _grimshaw(_tail(sim))
        if g is None:
            continue
        valid += 1
        above += _ad_gpd(sim, g[1], g[2]) >= stat
    return GoodnessOfFit(stat, (above + 1) / (valid + 1), valid)


def fit_gpd(
    samples: Sequence[float],
    threshold: float,
    *,
    level: float = LEVEL,
    min_exceedances: int = MIN_EXCEEDANCES,
    xi_range: tuple[float, float] = XI_SANE,
    bootstrap: int = BOOTSTRAP,
    gof_alpha: float = GOF_ALPHA,
    seed: int = 0,
) -> GpdFit | Refusal:
    """Fits the exceedances of ``threshold`` (values strictly above it) [Coles2001, ch. 4].

    The rate ``zeta = k / n`` gets a Wilson interval, ``(sigma, xi)`` the maximum-likelihood
    estimate of :func:`_grimshaw`, xi a profile-likelihood interval, and the fit an
    Anderson-Darling check. Refuses with fewer than ``min_exceedances`` exceedances, fewer than
    three distinct excesses, an optimiser failure, a shape outside ``xi_range`` (clipped to
    :data:`XI_SEARCH`) or a bootstrap p-value at or below ``gof_alpha`` (with the default 99
    replicates, 0.01 means no replicate fitted as badly as the data).
    """
    bad = _check_level(level) or _check_samples(samples, "samples")
    if bad is not None:
        return bad
    if not math.isfinite(threshold):
        return Refusal(RefusalReason.INVALID_INPUT, "the threshold is not finite")
    ys = [x - threshold for x in samples if x > threshold]
    k, n = len(ys), len(samples)
    need = max(min_exceedances, MIN_DISTINCT)
    if k < need:
        return Refusal(RefusalReason.TOO_FEW_EXCEEDANCES, f"{k} exceedances above the threshold, {need} required")
    if len(set(ys)) < MIN_DISTINCT:
        return Refusal(RefusalReason.DEGENERATE_DATA, f"fewer than {MIN_DISTINCT} distinct exceedances")
    t = _tail(ys)
    g = _grimshaw(t)
    if g is None:
        return Refusal(RefusalReason.OPTIMISER_FAILURE, "no finite likelihood maximum in the shape search domain")
    _, sigma, xi = g
    lo, hi = XI_SEARCH
    if xi <= lo + 1e-3 or xi >= hi - 1e-3:
        return Refusal(RefusalReason.SHAPE_OUT_OF_RANGE, f"the likelihood maximum lies on the edge of [{lo}, {hi}]")
    a, b = max(xi_range[0], lo), min(xi_range[1], hi)
    if not a <= xi <= b:
        return Refusal(RefusalReason.SHAPE_OUT_OF_RANGE, f"shape estimate outside the accepted range [{a}, {b}]")
    gof = _gof_gpd(t, sigma, xi, bootstrap, seed)
    if gof.p_value is not None and gof.p_value <= gof_alpha:
        return Refusal(
            RefusalReason.POOR_FIT,
            f"Anderson-Darling bootstrap p-value at or below {gof_alpha} ({gof.replicates} replicates)",
        )
    ll = _gpd_ll(sigma, xi, t)
    crit = chi2_1_quantile(level)
    state = [sigma]

    def dev(x: float) -> float:
        s, lx = _sigma_given_xi(x, t, state[0])
        if not math.isfinite(lx):
            return math.inf
        state[0] = s
        return 2.0 * (ll - lx)

    xi_lo = _bound(dev, xi, -1.0, 0.05, lo + 1e-6, crit, 1e-4)
    state[0] = sigma
    xi_hi = _bound(dev, xi, 1.0, 0.05, hi, crit, 1e-4)
    return GpdFit(
        threshold=threshold,
        n_attempts=n,
        n_exceedances=k,
        sigma=sigma,
        xi=xi,
        loglik=ll,
        xi_interval=Interval(xi, xi_lo, xi_hi),
        rate=wilson_interval(k, n, level),
        pwm=gpd_pwm(ys),
        gof=gof,
        level=level,
        excesses=t.ys,
        samples_sorted=tuple(sorted(samples)),
    )


class _TailProfile:
    """Profile likelihood of ``(level x, per-attempt exceedance probability P)`` under the joint
    model: binomial exceedance count with rate zeta and GPD excesses, so that
    ``P(X > x) = zeta (1 + xi (x - u) / sigma)^(-1/xi)`` [Coles2001, ch. 4]. Fixing ``(x, P)``
    gives ``sigma = xi (x - u) / ((P / zeta)^(-xi) - 1)``; the likelihood is then maximised over
    ``(logit zeta, xi)`` by Nelder-Mead. The binomial part carries the uncertainty of the rate
    (the Wilson interval of the fit reports it alone). With every sample above the threshold,
    zeta is 1 and only xi is free."""

    def __init__(self, fit: GpdFit) -> None:
        self.fit = fit
        self.t = _tail(fit.excesses)
        self.k, self.n = fit.n_exceedances, fit.n_attempts
        self.full = self.k == self.n
        ll_bin = (
            0.0 if self.full else self.k * math.log(self.k / self.n) + (self.n - self.k) * math.log1p(-self.k / self.n)
        )
        self.ll_hat = ll_bin + fit.loglik
        self.initial = [fit.xi] if self.full else [_logit(self.k / self.n), fit.xi]
        self.start = list(self.initial)

    def reset(self) -> None:
        self.start = list(self.initial)

    def deviance(self, x: float, log_p: float) -> float:
        y = x - self.fit.threshold
        if not y > 0.0 or not log_p < 0.0:
            return math.inf
        lo, hi = XI_SEARCH

        def neg(v: list[float]) -> float:
            if self.full:
                xi, lz, lbin = v[0], 0.0, 0.0
            else:
                xi = v[1]
                lz, l1z = _log_expit(v[0])
                lbin = self.k * lz + (self.n - self.k) * l1z
            if not lo < xi < hi:
                return math.inf
            lp = log_p - lz
            if not lp < 0.0 or abs(xi * lp) > 700.0:
                return math.inf
            sigma = -y / lp if abs(xi) < _EXP_EPS else xi * y / math.expm1(-xi * lp)
            ll = _gpd_ll(sigma, xi, self.t)
            return -(lbin + ll) if ll > -math.inf else math.inf

        if self.full:
            cands = [self.start] + [[v] for v in (0.0, 0.3, -0.3, 1.0, -0.8)]
        else:
            p = math.exp(log_p)
            a0 = self.start[0] if _log_expit(self.start[0])[0] > log_p + 1e-9 else _logit(min(2.0 * p, 0.5 * (1.0 + p)))
            cands = [self.start] + [[a0, v] for v in (self.start[1], 0.0, 0.3, -0.3, 1.0, -0.8)]
        start = next((c for c in cands if math.isfinite(neg(c))), None)
        if start is None:
            return math.inf
        v, f = nelder_mead(neg, start, [0.1] * len(start))
        if not math.isfinite(f):
            return math.inf
        self.start = v
        return 2.0 * (self.ll_hat + f)


def _probability_interval(
    dev: Callable[[float], float], log_p_hat: float, log_p_floor: float, crit: float, reset: Callable[[], None]
) -> Interval:
    """Profile interval of a probability, searched on the log scale (tolerance 1e-4 in log P)."""
    if log_p_hat == -math.inf:
        start = next((t0 for t0 in (log_p_floor - 2.0**j for j in range(1, 10)) if dev(t0) <= crit), None)
        if start is None:
            return Interval(0.0, 0.0, 0.0)
        reset()
        return Interval(0.0, 0.0, math.exp(_bound(dev, start, 1.0, 0.25, 0.0, crit, 1e-4)))
    lo = _bound(dev, log_p_hat, -1.0, 0.25, _LOG_TINY, crit, 1e-4)
    reset()
    hi = _bound(dev, log_p_hat, 1.0, 0.25, 0.0, crit, 1e-4)
    return Interval(math.exp(log_p_hat), 0.0 if lo <= _LOG_TINY + 1e-3 else math.exp(lo), math.exp(hi))


def _inverse(p: Interval) -> Interval:
    def inv(v: float) -> float:
        return 1.0 / v if v > 0.0 else math.inf

    return Interval(inv(p.estimate), inv(p.upper), inv(p.lower))


@dataclass(frozen=True)
class ReturnPeriod:
    """Per-attempt probability of exceeding a value and the expected attempts (and days)
    between exceedances, ``1 / P``, with the interval mapped through the same transform."""

    method: str
    probability: Interval
    attempts: Interval
    days: Interval | None

    def to_json(self) -> dict[str, Any]:
        return {
            "method": self.method,
            "probability": self.probability.to_json(),
            "attempts": self.attempts.to_json(),
            "days": None if self.days is None else self.days.to_json(),
        }


def _check_rate(attempts_per_day: float | None) -> Refusal | None:
    if attempts_per_day is not None and not (math.isfinite(attempts_per_day) and attempts_per_day > 0.0):
        return Refusal(RefusalReason.INVALID_INPUT, "attempts per day must be a positive finite number")
    return None


def return_period(fit: GpdFit, value: float, attempts_per_day: float | None = None) -> ReturnPeriod | Refusal:
    """Return period of ``value``: expected attempts between exceedances [Coles2001, ch. 4].

    Above the threshold, ``P = zeta * P(Y > value - u)`` with a joint profile-likelihood
    interval (rate and tail together, :class:`_TailProfile`). At or below the threshold the
    tail model does not apply and the empirical exceedance frequency with a Wilson interval is
    used. A value beyond the fitted upper end point (xi < 0) has an infinite return period.
    """
    bad = _check_rate(attempts_per_day)
    if bad is not None:
        return bad
    if not math.isfinite(value):
        return Refusal(RefusalReason.INVALID_INPUT, "the value is not finite")
    if value <= fit.threshold:
        count = len(fit.samples_sorted) - bisect.bisect_right(fit.samples_sorted, value)
        prob = wilson_interval(count, fit.n_attempts, fit.level)
        method = "empirical-wilson"
    else:
        prof = _TailProfile(fit)
        log_p_hat = math.log(fit.n_exceedances / fit.n_attempts) + _gpd_logsf(value - fit.threshold, fit.sigma, fit.xi)
        crit = chi2_1_quantile(fit.level)
        floor = math.log(fit.n_exceedances / fit.n_attempts)
        prob = _probability_interval(lambda lp: prof.deviance(value, lp), log_p_hat, floor, crit, prof.reset)
        method = "gpd-profile"
    attempts = _inverse(prob)
    days = None if attempts_per_day is None else attempts.scaled(1.0 / attempts_per_day)
    return ReturnPeriod(method, prob, attempts, days)


@dataclass(frozen=True)
class ReturnLevel:
    """Level exceeded on average once in ``attempts`` attempts, with its interval."""

    attempts: float
    days: float | None
    level: Interval

    def to_json(self) -> dict[str, Any]:
        return {"attempts": self.attempts, "days": self.days, "level": self.level.to_json()}


def return_level(fit: GpdFit, attempts: float, attempts_per_day: float | None = None) -> ReturnLevel | Refusal:
    """Level ``x_N = u + sigma / xi ((N zeta)^xi - 1)`` exceeded once in ``N`` attempts on
    average [Coles2001, ch. 4], with a joint profile-likelihood interval. Refuses when ``N``
    is shorter than the mean gap between threshold exceedances (the level would lie below u)."""
    bad = _check_rate(attempts_per_day)
    if bad is not None:
        return bad
    if not (math.isfinite(attempts) and attempts > 1.0):
        return Refusal(RefusalReason.INVALID_INPUT, "the number of attempts must be finite and above 1")
    zeta = fit.n_exceedances / fit.n_attempts
    if attempts * zeta <= 1.0:
        return Refusal(
            RefusalReason.INVALID_INPUT,
            "the return level lies below the threshold: use more attempts or a lower quantile",
        )
    est = fit.threshold + gpd_quantile_excess(1.0 / (attempts * zeta), fit.sigma, fit.xi)
    prof = _TailProfile(fit)
    log_p = -math.log(attempts)
    crit = chi2_1_quantile(fit.level)
    tol = 1e-4 * fit.sigma

    def dev(x: float) -> float:
        return prof.deviance(x, log_p)

    lo = _bound(dev, est, -1.0, 0.5 * fit.sigma, fit.threshold, crit, tol)
    prof.reset()
    hi = _bound(dev, est, 1.0, 0.5 * fit.sigma, math.inf, crit, tol)
    days = None if attempts_per_day is None else attempts / attempts_per_day
    return ReturnLevel(attempts, days, Interval(est, lo, hi))


# ---------------------------------------------------------------------------------------------
# Threshold diagnostics


@dataclass(frozen=True)
class MrlPoint:
    """Mean excess over a candidate threshold, with a normal-approximation interval."""

    quantile: float
    threshold: float
    exceedances: int
    mean_excess: Interval

    def to_json(self) -> dict[str, Any]:
        return {
            "quantile": self.quantile,
            "threshold": self.threshold,
            "exceedances": self.exceedances,
            "mean_excess": self.mean_excess.to_json(),
        }


def mean_residual_life(samples: Sequence[float], quantiles: Sequence[float], level: float = LEVEL) -> list[MrlPoint]:
    """Mean residual life over candidate thresholds [Coles2001, ch. 4]: above a threshold where
    the GPD holds, the mean excess is linear in the threshold."""
    z = statistics.NormalDist().inv_cdf(0.5 + level / 2.0)
    out: list[MrlPoint] = []
    for q in quantiles:
        u = threshold_at_quantile(samples, q)
        ys = [x - u for x in samples if x > u]
        if len(ys) < 2:
            continue
        m, sd = statistics.fmean(ys), statistics.stdev(ys)
        half = z * sd / math.sqrt(len(ys))
        out.append(MrlPoint(q, u, len(ys), Interval(m, m - half, m + half)))
    return out


@dataclass(frozen=True)
class StabilityPoint:
    """Shape (with its profile interval) and modified scale ``sigma - xi u`` at a threshold."""

    quantile: float
    threshold: float
    exceedances: int
    xi: Interval | None
    modified_scale: float | None
    refusal: RefusalReason | None

    def to_json(self) -> dict[str, Any]:
        return {
            "quantile": self.quantile,
            "threshold": self.threshold,
            "exceedances": self.exceedances,
            "xi": None if self.xi is None else self.xi.to_json(),
            "modified_scale": self.modified_scale,
            "refusal": None if self.refusal is None else self.refusal.value,
        }


def parameter_stability(
    samples: Sequence[float],
    quantiles: Sequence[float],
    level: float = LEVEL,
    min_exceedances: int = MIN_EXCEEDANCES,
) -> list[StabilityPoint]:
    """Parameter stability over candidate thresholds [Coles2001, ch. 4]: above a valid
    threshold, xi and ``sigma_u - xi u`` stay constant within their uncertainty. Fits here skip
    the goodness-of-fit bootstrap and accept any shape in :data:`XI_SEARCH`."""
    out: list[StabilityPoint] = []
    for q in quantiles:
        u = threshold_at_quantile(samples, q)
        k = sum(1 for x in samples if x > u)
        f = fit_gpd(samples, u, level=level, min_exceedances=min_exceedances, xi_range=XI_SEARCH, bootstrap=0)
        if isinstance(f, Refusal):
            out.append(StabilityPoint(q, u, k, None, None, f.reason))
        else:
            out.append(StabilityPoint(q, u, k, f.xi_interval, f.sigma - f.xi * u, None))
    return out


# ---------------------------------------------------------------------------------------------
# Generalised extreme value block maxima


def block_maxima(samples: Sequence[float], block_size: int) -> list[float]:
    """Maxima of consecutive complete blocks of ``block_size`` samples (in input order)."""
    if block_size < 1:
        raise ValueError("the block size must be at least 1")
    return [max(samples[i : i + block_size]) for i in range(0, len(samples) - block_size + 1, block_size)]


def _gev_ll(mu: float, sigma: float, xi: float, xs: Sequence[float]) -> float:
    """GEV log-likelihood [Coles2001, ch. 3]; the Gumbel case for xi -> 0."""
    if not sigma > 0.0:
        return -math.inf
    m = len(xs)
    if abs(xi) < _EXP_EPS:
        zs = [(x - mu) / sigma for x in xs]
        if min(zs) < -700.0:
            return -math.inf
        return -m * math.log(sigma) - sum(zs) - sum([math.exp(-z) for z in zs])
    s1 = s2 = 0.0
    for x in xs:
        tt = 1.0 + xi * (x - mu) / sigma
        if tt <= 0.0:
            return -math.inf
        e = -math.log(tt) / xi
        if e > 700.0:
            return -math.inf
        s1 += math.log(tt)
        s2 += math.exp(e)
    return -m * math.log(sigma) - (1.0 + 1.0 / xi) * s1 - s2


def _gev_logcdf(x: float, mu: float, sigma: float, xi: float) -> float:
    """log G(x); ``-inf`` below the lower end point (xi > 0), 0 above the upper one (xi < 0)."""
    z = (x - mu) / sigma
    if abs(xi) < _EXP_EPS:
        return -math.inf if z < -700.0 else -math.exp(-z)
    tt = 1.0 + xi * z
    if tt <= 0.0:
        return -math.inf if xi > 0.0 else 0.0
    e = -math.log(tt) / xi
    return -math.inf if e > 700.0 else -math.exp(e)


def _gev_mle(
    xs: Sequence[float], start: tuple[float, float, float] | None = None
) -> tuple[float, float, float, float] | None:
    """``(mu, sigma, xi, loglik)`` by Nelder-Mead over ``(mu, log sigma, xi)`` [NelderMead1965],
    started from the Gumbel moment estimates (mean ``mu + gamma sigma``, variance
    ``pi^2 sigma^2 / 6``) with several shapes, or from ``start``."""
    sd = statistics.stdev(xs)
    if not sd > 0.0:
        return None
    s0 = math.sqrt(6.0) * sd / math.pi
    mu0 = statistics.fmean(xs) - _EULER_GAMMA * s0
    lo, hi = XI_SEARCH

    def neg(v: list[float]) -> float:
        if not lo < v[2] < hi:
            return math.inf
        ll = _gev_ll(v[0], math.exp(v[1]), v[2], xs)
        return -ll if ll > -math.inf else math.inf

    starts = [[mu0, math.log(s0), x0] for x0 in (0.0, 0.2, -0.2)]
    if start is not None:
        starts = [[start[0], math.log(start[1]), start[2]]]
    best: tuple[list[float], float] | None = None
    for x0 in starts:
        if not math.isfinite(neg(x0)):
            continue
        v, f = nelder_mead(neg, x0, [0.2 * s0, 0.2, 0.1])
        if math.isfinite(f) and (best is None or f < best[1]):
            best = (v, f)
    if best is None:
        return None
    v = best[0]
    return v[0], math.exp(v[1]), v[2], -best[1]


def _ad_gev(xs: Sequence[float], mu: float, sigma: float, xi: float) -> float:
    lcdf = [_gev_logcdf(x, mu, sigma, xi) for x in sorted(xs)]
    lsf = [math.log(-math.expm1(v)) if v < 0.0 else _LOG_TINY for v in lcdf]
    return anderson_darling(lcdf, lsf)


def _gev_draw(rng: random.Random, mu: float, sigma: float, xi: float) -> float:
    w = math.log(-math.log(1.0 - rng.random()))
    return mu - sigma * w if abs(xi) < _EXP_EPS else mu + sigma * math.expm1(-xi * w) / xi


@dataclass(frozen=True)
class GevFit:
    """Block-maxima fit ``(mu, sigma, xi)``; a block is ``block_size`` consecutive attempts."""

    block_size: int | None
    n_blocks: int
    mu: float
    sigma: float
    xi: float
    loglik: float
    xi_interval: Interval
    gof: GoodnessOfFit
    level: float
    maxima: tuple[float, ...] = field(repr=False, compare=False)

    def to_json(self) -> dict[str, Any]:
        return {
            "block_size": self.block_size,
            "blocks": self.n_blocks,
            "mu": self.mu,
            "sigma": self.sigma,
            "xi": self.xi,
            "xi_interval": self.xi_interval.to_json(),
            "loglik": self.loglik,
            "goodness_of_fit": self.gof.to_json(),
            "level": self.level,
        }


def fit_gev(
    maxima: Sequence[float],
    *,
    block_size: int | None = None,
    level: float = LEVEL,
    min_blocks: int = MIN_BLOCKS,
    xi_range: tuple[float, float] = XI_SANE,
    bootstrap: int = BOOTSTRAP,
    gof_alpha: float = GOF_ALPHA,
    seed: int = 0,
) -> GevFit | Refusal:
    """Maximum-likelihood GEV fit of block maxima [Coles2001, ch. 3] with a profile-likelihood
    interval for xi and an Anderson-Darling check whose p-value comes from a parametric
    bootstrap [Stute1993]. Refusals as in :func:`fit_gpd`, with ``min_blocks`` maxima."""
    bad = _check_level(level) or _check_samples(maxima, "block maxima")
    if bad is not None:
        return bad
    m = len(maxima)
    if m < min_blocks:
        return Refusal(RefusalReason.TOO_FEW_EXCEEDANCES, f"{m} block maxima, {min_blocks} required")
    if len(set(maxima)) < MIN_DISTINCT:
        return Refusal(RefusalReason.DEGENERATE_DATA, f"fewer than {MIN_DISTINCT} distinct block maxima")
    xs = list(maxima)
    g = _gev_mle(xs)
    if g is None:
        return Refusal(RefusalReason.OPTIMISER_FAILURE, "no finite likelihood maximum in the shape search domain")
    mu, sigma, xi, ll = g
    lo, hi = XI_SEARCH
    if xi <= lo + 1e-3 or xi >= hi - 1e-3:
        return Refusal(RefusalReason.SHAPE_OUT_OF_RANGE, f"the likelihood maximum lies on the edge of [{lo}, {hi}]")
    a, b = max(xi_range[0], lo), min(xi_range[1], hi)
    if not a <= xi <= b:
        return Refusal(RefusalReason.SHAPE_OUT_OF_RANGE, f"shape estimate outside the accepted range [{a}, {b}]")
    stat = _ad_gev(xs, mu, sigma, xi)
    gof = GoodnessOfFit(stat, None, 0)
    if bootstrap > 0:
        rng = random.Random(seed)
        above = valid = 0
        for _ in range(bootstrap):
            sim = [_gev_draw(rng, mu, sigma, xi) for _ in range(m)]
            gs = _gev_mle(sim, (mu, sigma, xi))
            if gs is None:
                continue
            valid += 1
            above += _ad_gev(sim, gs[0], gs[1], gs[2]) >= stat
        gof = GoodnessOfFit(stat, (above + 1) / (valid + 1), valid)
        if gof.p_value is not None and gof.p_value <= gof_alpha:
            return Refusal(
                RefusalReason.POOR_FIT,
                f"Anderson-Darling bootstrap p-value at or below {gof_alpha} ({valid} replicates)",
            )
    crit = chi2_1_quantile(level)
    state = [mu, math.log(sigma)]

    def dev(x0: float) -> float:
        def neg(v: list[float]) -> float:
            lv = _gev_ll(v[0], math.exp(v[1]), x0, xs)
            return -lv if lv > -math.inf else math.inf

        cands = [state, [mu, math.log(sigma)], [statistics.fmean(xs), math.log(sigma)]]
        start = next((c for c in cands if math.isfinite(neg(c))), None)
        if start is None:
            return math.inf
        v, f = nelder_mead(neg, start, [0.2 * sigma, 0.2])
        if not math.isfinite(f):
            return math.inf
        state[:] = v
        return 2.0 * (ll + f)

    xi_lo = _bound(dev, xi, -1.0, 0.05, lo + 1e-6, crit, 1e-4)
    state[:] = [mu, math.log(sigma)]
    xi_hi = _bound(dev, xi, 1.0, 0.05, hi, crit, 1e-4)
    return GevFit(block_size, m, mu, sigma, xi, ll, Interval(xi, xi_lo, xi_hi), gof, level, tuple(xs))


class _GevProfile:
    """Profile likelihood of ``(level z, per-block exceedance probability p)``: with
    ``y_p = -log(1 - p)``, ``mu = z + sigma / xi (1 - y_p^(-xi))`` [Coles2001, ch. 3], and the
    likelihood is maximised over ``(log sigma, xi)`` by Nelder-Mead."""

    def __init__(self, fit: GevFit) -> None:
        self.fit = fit
        self.initial = [math.log(fit.sigma), fit.xi]
        self.start = list(self.initial)

    def reset(self) -> None:
        self.start = list(self.initial)

    def deviance(self, z: float, log_p: float) -> float:
        if not log_p < 0.0:
            return math.inf
        ly = log_p if log_p < -30.0 else math.log(-math.log1p(-math.exp(log_p)))
        lo, hi = XI_SEARCH
        xs = self.fit.maxima

        def neg(v: list[float]) -> float:
            sigma, xi = math.exp(v[0]), v[1]
            if not lo < xi < hi or abs(xi * ly) > 700.0:
                return math.inf
            mu = z + sigma * ly if abs(xi) < _EXP_EPS else z - sigma * math.expm1(-xi * ly) / xi
            ll = _gev_ll(mu, sigma, xi, xs)
            return -ll if ll > -math.inf else math.inf

        cands = [self.start] + [[self.start[0], v] for v in (0.0, 0.3, -0.3, 1.0, -0.8)]
        start = next((c for c in cands if math.isfinite(neg(c))), None)
        if start is None:
            return math.inf
        v, f = nelder_mead(neg, start, [0.2, 0.1])
        if not math.isfinite(f):
            return math.inf
        self.start = v
        return 2.0 * (self.fit.loglik + f)


@dataclass(frozen=True)
class GevReturnPeriod:
    """Per-block exceedance probability of a value and the expected blocks between exceedances."""

    probability: Interval
    blocks: Interval
    attempts: Interval | None
    days: Interval | None

    def to_json(self) -> dict[str, Any]:
        return {
            "method": "gev-profile",
            "probability_per_block": self.probability.to_json(),
            "blocks": self.blocks.to_json(),
            "attempts": None if self.attempts is None else self.attempts.to_json(),
            "days": None if self.days is None else self.days.to_json(),
        }


def gev_return_period(fit: GevFit, value: float, attempts_per_day: float | None = None) -> GevReturnPeriod | Refusal:
    """Expected number of blocks ``1 / (1 - G(value))`` until a block maximum exceeds ``value``,
    with a profile-likelihood interval; in attempts when the block size is known."""
    bad = _check_rate(attempts_per_day)
    if bad is not None:
        return bad
    if not math.isfinite(value):
        return Refusal(RefusalReason.INVALID_INPUT, "the value is not finite")
    lcdf = _gev_logcdf(value, fit.mu, fit.sigma, fit.xi)
    log_p_hat = 0.0 if lcdf == -math.inf else (-math.inf if lcdf == 0.0 else math.log(-math.expm1(lcdf)))
    prof = _GevProfile(fit)
    crit = chi2_1_quantile(fit.level)
    if log_p_hat == 0.0:
        prob = Interval(1.0, 1.0, 1.0)
    else:
        floor = math.log(1.0 / fit.n_blocks)
        prob = _probability_interval(lambda lp: prof.deviance(value, lp), log_p_hat, floor, crit, prof.reset)
    blocks = _inverse(prob)
    attempts = None if fit.block_size is None else blocks.scaled(fit.block_size)
    days = None if attempts is None or attempts_per_day is None else attempts.scaled(1.0 / attempts_per_day)
    return GevReturnPeriod(prob, blocks, attempts, days)


def gev_return_level(fit: GevFit, blocks: float) -> Interval | Refusal:
    """Level ``z_p = mu - sigma / xi (1 - y_p^(-xi))`` exceeded by one block maximum in
    ``blocks`` on average (``p = 1 / blocks``), with a profile-likelihood interval."""
    if not (math.isfinite(blocks) and blocks > 1.0):
        return Refusal(RefusalReason.INVALID_INPUT, "the number of blocks must be finite and above 1")
    log_p = -math.log(blocks)
    ly = math.log(-math.log1p(-1.0 / blocks))
    gumbel = abs(fit.xi) < _EXP_EPS
    est = fit.mu - fit.sigma * ly if gumbel else fit.mu + fit.sigma * math.expm1(-fit.xi * ly) / fit.xi
    prof = _GevProfile(fit)
    crit = chi2_1_quantile(fit.level)
    tol = 1e-4 * fit.sigma

    def dev(z: float) -> float:
        return prof.deviance(z, log_p)

    lo = _bound(dev, est, -1.0, 0.5 * fit.sigma, -math.inf, crit, tol)
    prof.reset()
    hi = _bound(dev, est, 1.0, 0.5 * fit.sigma, math.inf, crit, tol)
    return Interval(est, lo, hi)


# ---------------------------------------------------------------------------------------------
# Input and command line


@dataclass(frozen=True)
class Column:
    """One numeric column of a CSV, decoded from fixed point by ``scale``."""

    name: str
    scale: float
    snapshot: str
    values: list[float] = field(repr=False)
    #: The seal-level filter applied to a share-archive export (ADR 0062), if any.
    level_filter: dict[str, Any] | None = None


#: Header of a share-archive export (ADR 0054, ADR 0062): S, seal level, level reached, tail flag
#: and calibration flag, then the descriptor.
ARCHIVE_HEADER = ["index", "s", "seal_level", "level", "tail", "calibration"]


def _int_cell(cells: list[str], j: int, line: int, name: str) -> int:
    try:
        return int(cells[j].strip())
    except ValueError:
        raise ValueError(f"line {line}: column {name!r} is not an integer") from None


def level_filter(
    header: list[str], rows: list[list[str]], common_level: str = "auto"
) -> tuple[list[int], dict[str, Any]]:
    """The rows of a share-archive export kept by the seal-level filter (ADR 0062).

    A share is certified only when S reached its seal level, so shares sealed at different levels
    are truncated at different thresholds. A fit keeps one common calibrated level L: shares
    sealed at or below L that reached L, and calibration runs (unconditional samples) that
    reached L; the sample is then S given S >= Cal(L). ``common_level`` is ``auto`` (the L that
    keeps the most rows; ties go to the lower L), ``none`` (calibration runs only, no truncation)
    or an integer in bit units. Returns the kept row indices and the filter's description."""
    js, jl, jc = header.index("seal_level"), header.index("level"), header.index("calibration")
    parsed = [
        (
            _int_cell(r, js, i + 2, "seal_level"),
            _int_cell(r, jl, i + 2, "level"),
            _int_cell(r, jc, i + 2, "calibration"),
        )
        for i, r in enumerate(rows)
    ]
    if any(c not in (0, 1) for _, _, c in parsed):
        raise ValueError("the calibration column holds 0 or 1")

    def kept(level: int | None) -> list[int]:
        if level is None:
            return [i for i, (_, _, c) in enumerate(parsed) if c == 1]
        return [i for i, (s, lv, c) in enumerate(parsed) if (c == 1 or s <= level) and lv >= level]

    if common_level == "auto":
        # The count of kept shares peaks at a share's seal level; calibration rows only lower it
        # as L rises, so the seal levels and "no truncation" are the only candidates.
        candidates: list[int | None] = [None, *sorted({s for s, _, c in parsed if c == 0})]
        best = max(candidates, key=lambda lv: (len(kept(lv)), -(lv if lv is not None else -(1 << 62))))
    elif common_level == "none":
        best = None
    else:
        try:
            best = int(common_level)
        except ValueError:
            raise ValueError("the common level is auto, none or an integer in bit units") from None
    idx = kept(best)
    return idx, {"common_level": best, "rows": len(rows), "kept": len(idx)}


def read_column(path: Path, column: str, scale: float | None = None, common_level: str = "auto") -> Column:
    """Reads ``column`` from a CSV. A ``brain-dataset`` file (header ``index,s,...``) holds S in
    Q32.32 and the other columns in Q16.16; the default scale decodes them (``2^32`` or
    ``2^16``), a plain CSV is read as is. A share-archive export (:data:`ARCHIVE_HEADER`) is
    filtered to a common calibrated level first (:func:`level_filter`). Errors name the line,
    never the cell content."""
    raw = path.read_bytes()
    try:
        text = raw.decode("ascii")
    except UnicodeDecodeError:
        raise ValueError("the input is not an ASCII CSV") from None
    lines = text.strip().splitlines()
    if len(lines) < 2:
        raise ValueError("the input has no data rows")
    header = [h.strip() for h in lines[0].split(",")]
    if column not in header:
        raise ValueError(f"column {column!r} is not in the header")
    j = header.index(column)
    brain = header[:2] == ["index", "s"]
    if scale is None:
        scale = float(1 << 32) if brain and column == "s" else (float(1 << 16) if brain else 1.0)
    if not (math.isfinite(scale) and scale > 0.0):
        raise ValueError("the scale must be a positive finite number")
    rows: list[list[str]] = []
    for i, line in enumerate(lines[1:], start=2):
        cells = line.split(",")
        if len(cells) != len(header):
            raise ValueError(f"line {i} has {len(cells)} cells, the header has {len(header)}")
        rows.append(cells)
    described: dict[str, Any] | None = None
    numbered = list(enumerate(rows, start=2))
    if header[: len(ARCHIVE_HEADER)] == ARCHIVE_HEADER:
        kept_rows, described = level_filter(header, rows, common_level)
        numbered = [numbered[k] for k in kept_rows]
    values: list[float] = []
    for i, cells in numbered:
        cell = cells[j].strip()
        try:
            v = int(cell) / scale
        except ValueError:
            try:
                v = float(cell) / scale
            except ValueError:
                raise ValueError(f"line {i}: column {column!r} is not a number") from None
        if not math.isfinite(v):
            raise ValueError(f"line {i}: column {column!r} is not finite")
        values.append(v)
    return Column(column, scale, hashlib.sha256(raw).hexdigest(), values, described)


def analyse(
    col: Column,
    *,
    threshold_quantile: float = 0.99,
    value: float | None = None,
    attempts_per_day: float | None = None,
    return_attempts: Sequence[float] = (),
    block_size: int | None = None,
    level: float = LEVEL,
    min_exceedances: int = MIN_EXCEEDANCES,
    xi_range: tuple[float, float] = XI_SANE,
    bootstrap: int = BOOTSTRAP,
    seed: int = 0,
    diagnostic_quantiles: Sequence[float] = DIAGNOSTIC_QUANTILES,
) -> tuple[dict[str, Any], bool]:
    """Everything the ``evt`` command prints, and whether the GPD fit was refused."""
    xs = col.values
    out: dict[str, Any] = {
        "format": FORMAT,
        "input": {"column": col.name, "scale": col.scale, "samples": len(xs), "data_snapshot": col.snapshot},
        "threshold_quantile": threshold_quantile,
    }
    if col.level_filter is not None:
        out["input"]["level_filter"] = col.level_filter
    if not 0.0 < threshold_quantile < 1.0:
        out["gpd"] = Refusal(RefusalReason.INVALID_INPUT, "the threshold quantile must lie in (0, 1)").to_json()
        return out, True
    bad = _check_samples(xs, "samples")
    fit: GpdFit | Refusal = (
        bad
        if bad is not None
        else fit_gpd(
            xs,
            threshold_at_quantile(xs, threshold_quantile),
            level=level,
            min_exceedances=min_exceedances,
            xi_range=xi_range,
            bootstrap=bootstrap,
            seed=seed,
        )
    )
    out["gpd"] = fit.to_json()
    if isinstance(fit, GpdFit):
        if value is not None:
            out["return_period"] = return_period(fit, value, attempts_per_day).to_json()
        out["return_levels"] = [return_level(fit, n, attempts_per_day).to_json() for n in return_attempts]
    if block_size is not None:
        gev = fit_gev(
            block_maxima(xs, block_size),
            block_size=block_size,
            level=level,
            xi_range=xi_range,
            bootstrap=bootstrap,
            seed=seed,
        )
        out["gev"] = gev.to_json()
        if isinstance(gev, GevFit):
            if value is not None:
                out["gev_return_period"] = gev_return_period(gev, value, attempts_per_day).to_json()
            levels = (gev_return_level(gev, n / block_size) for n in return_attempts)
            out["gev_return_levels"] = [
                {"attempts": n, "level": lv.to_json()} for n, lv in zip(return_attempts, levels, strict=True)
            ]
    if bad is None:
        qs = sorted(set(diagnostic_quantiles))
        out["diagnostics"] = {
            "mean_residual_life": [p.to_json() for p in mean_residual_life(xs, qs, level)],
            "parameter_stability": [p.to_json() for p in parameter_stability(xs, qs, level, min_exceedances)],
        }
    out["label"] = LABEL
    return out, isinstance(fit, Refusal)
