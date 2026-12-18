"""Cryptographic predicates used by the state transition (§6.2).

- Ed25519 with strict verification, written out from RFC 8032 so the specification does not
  depend on a library: canonical, non-small-order public key; canonical S < L; R a canonical
  encoding of a point that is not of small order; cofactorless equation [S]B = R + [k]A.
- ML-DSA-65 (FIPS 204) through :data:`ML_DSA`, the readable implementation of `mldsa.py` (ADR 0134).
"""

from __future__ import annotations

import hashlib
from collections.abc import Callable
from dataclasses import dataclass

from . import mldsa

# --- Ed25519 (RFC 8032) -----------------------------------------------------------------------

P = 2**255 - 19
L = 2**252 + 27742317777372353535851937790883648493
D = (-121665 * pow(121666, P - 2, P)) % P
SQRT_M1 = pow(2, (P - 1) // 4, P)

Point = tuple[int, int, int, int]  # extended coordinates (X, Y, Z, T)
IDENTITY: Point = (0, 1, 1, 0)


def _add(p: Point, q: Point) -> Point:
    a = (p[1] - p[0]) * (q[1] - q[0]) % P
    b = (p[1] + p[0]) * (q[1] + q[0]) % P
    c = 2 * p[3] * q[3] * D % P
    d = 2 * p[2] * q[2] % P
    e, f, g, h = b - a, d - c, d + c, b + a
    return (e * f % P, g * h % P, f * g % P, e * h % P)


def _mul(s: int, p: Point) -> Point:
    q = IDENTITY
    while s > 0:
        if s & 1:
            q = _add(q, p)
        p = _add(p, p)
        s >>= 1
    return q


def _equal(p: Point, q: Point) -> bool:
    return (p[0] * q[2] - q[0] * p[2]) % P == 0 and (p[1] * q[2] - q[1] * p[2]) % P == 0


def _recover_x(y: int, sign: int) -> int | None:
    if y >= P:
        return None
    x2 = (y * y - 1) * pow(D * y * y + 1, P - 2, P) % P
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (P + 3) // 8, P)
    if (x * x - x2) % P != 0:
        x = x * SQRT_M1 % P
    if (x * x - x2) % P != 0:
        return None
    if (x & 1) != sign:
        x = P - x
    return x


def _decompress(b: bytes) -> Point | None:
    """Canonical decoding only: y < p and no negative zero."""
    if len(b) != 32:
        return None
    y = int.from_bytes(b, "little")
    sign = y >> 255
    y &= (1 << 255) - 1
    x = _recover_x(y, sign)
    if x is None:
        return None
    return (x, y, 1, x * y % P)


_GY = 4 * pow(5, P - 2, P) % P
_GX = _recover_x(_GY, 0)
assert _GX is not None
BASE: Point = (_GX, _GY, 1, _GX * _GY % P)


def _small_order(p: Point) -> bool:
    return _equal(_mul(8, p), IDENTITY)


def ed25519_public_key_ok(public_key: bytes) -> bool:
    """Canonical encoding of a point that is not of small order."""
    a = _decompress(public_key)
    return a is not None and not _small_order(a)


def ed25519_verify_strict(public_key: bytes, message: bytes, signature: bytes) -> bool:
    if len(signature) != 64:
        return False
    a = _decompress(public_key)
    r = _decompress(signature[:32])
    s = int.from_bytes(signature[32:], "little")
    if a is None or r is None or s >= L or _small_order(a) or _small_order(r):
        return False
    k = int.from_bytes(hashlib.sha512(signature[:32] + public_key + message).digest(), "little") % L
    return _equal(_mul(s, BASE), _add(r, _mul(k, a)))


# --- ML-DSA-65 oracle (ADR 0134) ---------------------------------------------------------------


@dataclass
class MlDsaOracle:
    """ML-DSA-65 verification (FIPS 204, pure external interface): the readable implementation in
    ``mldsa.py``, written from the standard and tested on the NIST vectors, independent of the Rust
    library of the node. A test can swap in another function."""

    verify: Callable[[bytes, bytes, bytes, bytes], bool] = mldsa.verify


ML_DSA = MlDsaOracle()
TX_ML_DSA_65_CONTEXT = b"swanomaly/v1/tx-ml-dsa-65"
