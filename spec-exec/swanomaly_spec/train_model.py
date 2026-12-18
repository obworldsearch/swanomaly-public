"""The integer network and the update rule of the training step (ADR 0142), ported from
``crates/swanomaly-mined-train`` (``intnet.rs``, the update of ``intagg.rs``, ``chain.rs``) for the golden-vector test.

What it checks: given the *examples* (features Q16 and labels) that the simulators produced, the forward pass, the
gradient, the clip, the update and the model hash are the same integers in two independent implementations, on every
table. The simulators themselves (which give the examples) stay an oracle (see ``train.py``): they are the table
engines, checked by their own golden vectors.

Integer arithmetic only. Rust ``>>`` on ``i64`` is an arithmetic shift (floor), as Python's ``>>``; Rust ``/``
truncates toward zero, so :func:`div_trunc` is used wherever the Rust code divides signed numbers.
"""

from __future__ import annotations

import math

from . import hashing as h

FRAC = 16
ONE = 1 << FRAC
INPUT_LIMIT = 8 * ONE
ACT_LIMIT = 256 * ONE
LOGIT_LIMIT = 16 * ONE
I64_MAX = 2**63 - 1
I64_MIN = -(2**63)
I32_MIN, I32_MAX = -(2**31), 2**31 - 1
MODEL_TAG = "swanomaly/v1/mined-train/model"
INIT_TAG = "swanomaly/v1/mined-train/init"
CONTRIB_TAG = "swanomaly/v1/mined-train/contribution"
KNOTS = (22, 60, 162, 439, 1179, 3108, 7812, 17625, 32768, 47911, 57724, 62428, 64357, 65097, 65374, 65476, 65514)


def clamp(v: int, lo: int, hi: int) -> int:
    return max(lo, min(hi, v))


def div_trunc(a: int, b: int) -> int:
    """Signed division truncating toward zero (Rust ``/``)."""
    q = abs(a) // abs(b)
    return q if (a >= 0) == (b >= 0) else -q


def sat_add(a: int, b: int) -> int:
    return clamp(a + b, I64_MIN, I64_MAX)


def sigmoid_q16(x: int) -> int:
    x = clamp(x, -8 * ONE, 8 * ONE - 1)
    shifted = x + 8 * ONE
    k = shifted >> FRAC
    frac = shifted & (ONE - 1)
    a, b = KNOTS[k], KNOTS[k + 1]
    return a + (((b - a) * frac) >> FRAC)


def params(dim: int, hidden: int) -> int:
    return dim + 1 if hidden == 0 else hidden * dim + hidden + hidden + 1


def init_weights(dim: int, hidden: int, seed: bytes) -> list[int]:
    """``Model::init``: a logistic model starts at zero; a network from the hash blocks of ``seed`` (±0.125)."""
    n = params(dim, hidden)
    if hidden == 0:
        return [0] * n
    w: list[int] = []
    counter = 0
    while len(w) < n:
        block = h.tagged_hash(INIT_TAG, seed, counter.to_bytes(8, "little"))
        counter += 1
        for i in range(0, 32, 2):
            if len(w) == n:
                break
            v = int.from_bytes(block[i : i + 2], "little") - 32_768
            w.append(clamp(div_trunc(v, 4), I32_MIN, I32_MAX))
    return w


def model_hash(dim: int, hidden: int, weights: list[int]) -> bytes:
    body = b"".join(x.to_bytes(4, "little", signed=True) for x in weights)
    return h.tagged_hash(MODEL_TAG, dim.to_bytes(8, "little"), hidden.to_bytes(8, "little"), body)


def vector_hash(v: list[int]) -> bytes:
    body = b"".join(x.to_bytes(8, "little", signed=True) for x in v)
    return h.tagged_hash(CONTRIB_TAG, len(v).to_bytes(8, "little"), body)


def _forward(dim: int, hidden: int, w: list[int], x: list[int]) -> tuple[list[int], list[int], int]:
    if hidden == 0:
        acc = sum(xi * wi for xi, wi in zip(x, w[:dim], strict=True))
        return [], [], clamp((acc >> FRAC) + w[dim], -LOGIT_LIMIT, LOGIT_LIMIT)
    w1, b1, w2, b2 = w[: hidden * dim], w[hidden * dim : hidden * dim + hidden], w[hidden * dim + hidden : -1], w[-1]
    z: list[int] = []
    a: list[int] = []
    for u in range(hidden):
        acc = sum(xi * wi for xi, wi in zip(x, w1[u * dim : (u + 1) * dim], strict=True))
        zh = (acc >> FRAC) + b1[u]
        z.append(zh)
        a.append(clamp(zh, 0, ACT_LIMIT))
    acc = sum(ai * wi for ai, wi in zip(a, w2, strict=True))
    return z, a, clamp((acc >> FRAC) + b2, -LOGIT_LIMIT, LOGIT_LIMIT)


def _clamp_input(features: list[int]) -> list[int]:
    return [clamp(v, -INPUT_LIMIT, INPUT_LIMIT) for v in features]


def predict(dim: int, hidden: int, w: list[int], features: list[int]) -> int:
    return sigmoid_q16(_forward(dim, hidden, w, _clamp_input(features))[2])


def add_gradient(dim: int, hidden: int, w: list[int], features: list[int], positive: bool, acc: list[int]) -> None:
    """Adds the gradient of one example to ``acc`` (error p - y as the logit gradient)."""
    x = _clamp_input(features)
    pre, act, logit = _forward(dim, hidden, w, x)
    err = sigmoid_q16(logit) - (ONE if positive else 0)
    if hidden == 0:
        for col in range(dim):
            acc[col] = sat_add(acc[col], (err * x[col]) >> FRAC)
        acc[dim] = sat_add(acc[dim], err)
        return
    b1_start = hidden * dim
    w2_start = b1_start + hidden
    b2_idx = w2_start + hidden
    for unit in range(hidden):
        d_act = (err * w[w2_start + unit]) >> FRAC if 0 < pre[unit] < ACT_LIMIT else 0
        for col in range(dim):
            acc[unit * dim + col] = sat_add(acc[unit * dim + col], (d_act * x[col]) >> FRAC)
        acc[b1_start + unit] = sat_add(acc[b1_start + unit], d_act)
        acc[w2_start + unit] = sat_add(acc[w2_start + unit], (err * act[unit]) >> FRAC)
    acc[b2_idx] = sat_add(acc[b2_idx], err)


def isqrt(n: int) -> int:
    """Largest r with r * r <= n (Python's exact integer square root)."""
    return math.isqrt(n)


def clip_l2(v: list[int], max_norm: int) -> list[int]:
    """Scales ``v`` down so that its Euclidean norm is at most ``max_norm``; truncation toward zero."""
    mx = abs(max_norm)
    sq = sum(x * x for x in v)
    if sq <= mx * mx:
        return list(v)
    norm = max(isqrt(sq), 1)
    return [div_trunc(x * mx, norm) for x in v]


def apply_update(w: list[int], update: list[int], lr: int) -> list[int]:
    return [
        clamp(wi - ((clamp(u * lr, I64_MIN, I64_MAX)) >> FRAC), I32_MIN, I32_MAX)
        for wi, u in zip(w, update, strict=True)
    ]


def train_step(
    dim: int, hidden: int, w: list[int], examples: list[tuple[list[int], bool]], lr: int, clip: int
) -> list[int]:
    """The weights after one step on the examples that completed: mean gradient (toward zero), clipped, applied."""
    if not examples:
        return list(w)
    total = [0] * params(dim, hidden)
    for features, positive in examples:
        add_gradient(dim, hidden, w, features, positive, total)
    mean = [div_trunc(s, len(examples)) for s in total]
    return apply_update(w, clip_l2(mean, clip), lr)


def heldout_sums(
    dim: int, hidden: int, w: list[int], examples: list[tuple[list[int], bool]], baseline_q16: int
) -> tuple[int, int, int]:
    """Squared errors (Q32, exact) of the model and of the constant baseline, and the count."""
    score = base = 0
    for features, positive in examples:
        target = ONE if positive else 0
        score += (predict(dim, hidden, w, features) - target) ** 2
        base += (baseline_q16 - target) ** 2
    return score, base, len(examples)
