"""ML-DSA-65 verification (FIPS 204, pure external interface), for the specification executor (ADR 0134).

A readable, slow (tens of milliseconds) implementation of ``ML-DSA.Verify`` written from the standard,
independent of the Rust library the node uses. It checks nothing but verification: no key generation,
no signing. Its tests run the NIST ACVP cases kept for the Rust crate
(``crates/swanomaly-crypto/tests/data/ml-dsa-65-acvp.txt``) and the signatures the Rust node makes.
"""

from __future__ import annotations

import hashlib
from functools import lru_cache

Q = 8380417
D = 13
K = 6
L = 5
TAU = 49
LAMBDA_BYTES = 48  # lambda / 4 for ML-DSA-65 (lambda = 192)
GAMMA1 = 1 << 19
GAMMA2 = (Q - 1) // 32
BETA = 196  # tau * eta
OMEGA = 55
N = 256

PUBLIC_KEY_LEN = 32 + K * 320  # 1,952
Z_POLY_LEN = 640  # 20 bits per coefficient
SIGNATURE_LEN = LAMBDA_BYTES + L * Z_POLY_LEN + OMEGA + K  # 3,309
MAX_CONTEXT_LEN = 255

_INV_256 = 8347681  # 256^-1 mod q


def _bit_reverse8(value: int) -> int:
    return int(f"{value:08b}"[::-1], 2)


_ZETAS = [pow(1753, _bit_reverse8(i), Q) for i in range(N)]


def _ntt(poly: list[int]) -> list[int]:
    w = list(poly)
    m = 0
    length = 128
    while length >= 1:
        for start in range(0, N, 2 * length):
            m += 1
            z = _ZETAS[m]
            for j in range(start, start + length):
                t = z * w[j + length] % Q
                w[j + length] = (w[j] - t) % Q
                w[j] = (w[j] + t) % Q
        length //= 2
    return w


def _inverse_ntt(poly: list[int]) -> list[int]:
    w = list(poly)
    m = N
    length = 1
    while length < N:
        for start in range(0, N, 2 * length):
            m -= 1
            z = -_ZETAS[m]
            for j in range(start, start + length):
                t = w[j]
                w[j] = (t + w[j + length]) % Q
                w[j + length] = z * (t - w[j + length]) % Q
        length *= 2
    return [x * _INV_256 % Q for x in w]


def _shake(name: str, data: bytes, length: int) -> bytes:
    h = hashlib.shake_128(data) if name == "128" else hashlib.shake_256(data)
    return h.digest(length)


def _rej_ntt_poly(seed: bytes) -> list[int]:
    """Algorithm 30: a polynomial in the NTT domain from SHAKE128, three bytes at a time."""
    length = 1_008
    while True:
        stream = _shake("128", seed, length)
        out: list[int] = []
        for i in range(0, length - 2, 3):
            z = stream[i] | (stream[i + 1] << 8) | ((stream[i + 2] & 0x7F) << 16)
            if z < Q:
                out.append(z)
                if len(out) == N:
                    return out
        length *= 2


@lru_cache(maxsize=16)
def _expand_a(rho: bytes) -> tuple[tuple[tuple[int, ...], ...], ...]:
    return tuple(tuple(tuple(_rej_ntt_poly(rho + bytes([s, r]))) for s in range(L)) for r in range(K))


def _sample_in_ball(seed: bytes) -> list[int]:
    """Algorithm 29: a polynomial with TAU coefficients of plus or minus one."""
    stream = _shake("256", seed, 8 + 2_048)
    signs = int.from_bytes(stream[:8], "little")
    pos = 8
    c = [0] * N
    for i in range(N - TAU, N):
        while True:
            j = stream[pos]
            pos += 1
            if j <= i:
                break
        c[i] = c[j]
        c[j] = 1 - 2 * ((signs >> (i + TAU - N)) & 1)
    return c


def _unpack(data: bytes, bits: int) -> list[int]:
    """The ``bits``-wide little-endian coefficients of a polynomial."""
    value = int.from_bytes(data, "little")
    mask = (1 << bits) - 1
    return [(value >> (bits * i)) & mask for i in range(N)]


def _hint_unpack(data: bytes) -> list[list[int]] | None:
    """Algorithm 21: the hint polynomials, or None when the encoding is not canonical."""
    h = [[0] * N for _ in range(K)]
    index = 0
    for i in range(K):
        end = data[OMEGA + i]
        if end < index or end > OMEGA:
            return None
        first = index
        while index < end:
            if index > first and data[index - 1] >= data[index]:
                return None
            h[i][data[index]] = 1
            index += 1
    if any(data[i] != 0 for i in range(index, OMEGA)):
        return None
    return h


def _use_hint(hint: int, r: int) -> int:
    """Algorithms 40, 37: the high bits of ``r``, corrected by the hint."""
    rp = r % Q
    r0 = rp % (2 * GAMMA2)
    if r0 > GAMMA2:
        r0 -= 2 * GAMMA2
    if rp - r0 == Q - 1:
        r1, r0 = 0, r0 - 1
    else:
        r1 = (rp - r0) // (2 * GAMMA2)
    if hint == 1:
        return (r1 + 1) % 16 if r0 > 0 else (r1 - 1) % 16
    return r1


def verify(public_key: bytes, message: bytes, context: bytes, signature: bytes) -> bool:
    """``ML-DSA.Verify`` (Algorithm 3) with a context string; True only for a valid signature."""
    if len(public_key) != PUBLIC_KEY_LEN or len(signature) != SIGNATURE_LEN or len(context) > MAX_CONTEXT_LEN:
        return False
    rho, t1_bytes = public_key[:32], public_key[32:]
    t1 = [_unpack(t1_bytes[320 * i : 320 * (i + 1)], 10) for i in range(K)]
    c_tilde = signature[:LAMBDA_BYTES]
    z_bytes = signature[LAMBDA_BYTES : LAMBDA_BYTES + L * Z_POLY_LEN]
    z = [[GAMMA1 - v for v in _unpack(z_bytes[Z_POLY_LEN * i : Z_POLY_LEN * (i + 1)], 20)] for i in range(L)]
    h = _hint_unpack(signature[LAMBDA_BYTES + L * Z_POLY_LEN :])
    if h is None:
        return False
    if any(abs(v) >= GAMMA1 - BETA for poly in z for v in poly):
        return False

    a_hat = _expand_a(rho)
    tr = _shake("256", public_key, 64)
    mu = _shake("256", tr + bytes([0, len(context)]) + context + message, 64)
    c_hat = _ntt([v % Q for v in _sample_in_ball(c_tilde)])
    z_hat = [_ntt([v % Q for v in poly]) for poly in z]
    t1_hat = [_ntt([v * (1 << D) % Q for v in poly]) for poly in t1]

    w1 = bytearray()
    for r in range(K):
        acc = [0] * N
        for s in range(L):
            row, zs = a_hat[r][s], z_hat[s]
            for i in range(N):
                acc[i] += row[i] * zs[i]
        w_hat = [(acc[i] - c_hat[i] * t1_hat[r][i]) % Q for i in range(N)]
        w_approx = _inverse_ntt(w_hat)
        coefficients = [_use_hint(h[r][i], w_approx[i]) for i in range(N)]
        for i in range(0, N, 2):  # four bits per coefficient
            w1.append(coefficients[i] | (coefficients[i + 1] << 4))
    expected = _shake("256", mu + bytes(w1), LAMBDA_BYTES)
    return expected == c_tilde
