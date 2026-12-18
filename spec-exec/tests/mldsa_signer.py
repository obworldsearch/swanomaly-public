"""TEST-ONLY ML-DSA-65 signer (FIPS 204 KeyGen_internal and Sign_internal) that can SKIP one rejection check.

Why it exists (gate 4 of ADR 0144, finding S1). The verifier refuses a signature whose response ``z`` has an
infinity norm of ``gamma1 - beta = 524,092`` or more. A test that corrupts ``z`` of a valid signature also breaks the
commitment-hash equation, so it cannot tell a verifier that bounds ``z`` correctly from one that is off by one (or
that does not bound it at all). A signer that follows FIPS 204 but does not reject on ``||z||inf`` produces signatures
whose hash equation HOLDS and whose ``z`` is exactly where the test wants it: 524,091 (must be accepted), 524,092 and
more (must be refused). The same goes for the low-bits check (``||r0||inf >= gamma2 - beta``), which the verifier does
not perform at all: a signature that skips it verifies or not depending only on the hash equation.

This module is never imported by ``swanomaly_spec`` and is not part of the specification executor: it lives in the test
folder and has no dependency beyond the standard library and the verifier's own transforms (NTT, ExpandA,
SampleInBall, ``_use_hint``'s rounding), which it reuses. It is slow (about 0.1 s per attempt) and meant for small,
fixed corpora: see ``gen_mldsa_znorm_corpus.py`` and ``crates/swanomaly-crypto/tests/data/mldsa-znorm-corpus.txt``.

Nothing here is a secret: the keys are throwaway test seeds.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

from swanomaly_spec import mldsa as m

Q, K, L, N, D = m.Q, m.K, m.L, m.N, m.D
GAMMA1, GAMMA2, BETA, OMEGA, TAU = m.GAMMA1, m.GAMMA2, m.BETA, m.OMEGA, m.TAU
Z_BOUND = GAMMA1 - BETA  # 524,092: a signature with max|z| >= Z_BOUND must be refused
R0_BOUND = GAMMA2 - BETA  # 261,692: the signer's low-bits check
ETA = 4

Poly = list[int]


def _h(data: bytes, length: int) -> bytes:
    return hashlib.shake_256(data).digest(length)


def _centered(x: int) -> int:
    x %= Q
    return x - Q if x > Q // 2 else x


def _pack(coefficients: Poly, bits: int) -> bytes:
    value = 0
    for i, c in enumerate(coefficients):
        value |= c << (bits * i)
    return value.to_bytes(N * bits // 8, "little")


def _rej_bounded_poly(seed: bytes) -> Poly:
    """Algorithm 31 (RejBoundedPoly) for eta = 4: coefficients in [-4, 4] from the half-bytes of SHAKE256."""
    length = 512
    while True:
        stream = _h(seed, length)
        out: Poly = []
        for byte in stream:
            for half in (byte & 15, byte >> 4):
                if half < 9:
                    out.append(ETA - half)
                    if len(out) == N:
                        return out
        length *= 2


def _decompose(r: int) -> tuple[int, int]:
    """Algorithm 36: ``(r1, r0)`` with ``r = r1 * 2 * gamma2 + r0 (mod q)``, ``r0`` in ``(-gamma2, gamma2]``."""
    rp = r % Q
    r0 = rp % (2 * GAMMA2)
    if r0 > GAMMA2:
        r0 -= 2 * GAMMA2
    if rp - r0 == Q - 1:
        return 0, r0 - 1
    return (rp - r0) // (2 * GAMMA2), r0


def _power2round(r: int) -> tuple[int, int]:
    rp = r % Q
    r0 = rp % (1 << D)
    if r0 > (1 << (D - 1)):
        r0 -= 1 << D
    return (rp - r0) >> D, r0


def _mul_acc(row: tuple[tuple[int, ...], ...], vector_hat: list[Poly]) -> Poly:
    """One row of ``A_hat * vector_hat`` (pointwise in the NTT domain), then back to the coefficient domain."""
    acc = [0] * N
    for a, v in zip(row, vector_hat, strict=True):
        for i in range(N):
            acc[i] += a[i] * v[i]
    return m._inverse_ntt([x % Q for x in acc])


@dataclass(frozen=True)
class Key:
    """A throwaway ML-DSA-65 key pair, expanded."""

    seed: bytes
    rho: bytes
    k_key: bytes
    public_key: bytes
    tr: bytes
    s1_hat: list[Poly]
    s2_hat: list[Poly]
    t0_hat: list[Poly]


def keygen(seed: bytes) -> Key:
    """``ML-DSA.KeyGen_internal(xi)``: the public key must equal the one the Rust crate derives from the same seed."""
    assert len(seed) == 32
    expanded = _h(seed + bytes([K, L]), 128)
    rho, rho_prime, k_key = expanded[:32], expanded[32:96], expanded[96:]
    a_hat = m._expand_a(rho)
    s1 = [_rej_bounded_poly(rho_prime + r.to_bytes(2, "little")) for r in range(L)]
    s2 = [_rej_bounded_poly(rho_prime + (L + r).to_bytes(2, "little")) for r in range(K)]
    s1_hat = [m._ntt([v % Q for v in p]) for p in s1]
    t1: list[Poly] = []
    t0: list[Poly] = []
    for r in range(K):
        product = _mul_acc(a_hat[r], s1_hat)
        rounded = [_power2round(product[i] + s2[r][i]) for i in range(N)]
        t1.append([a for a, _ in rounded])
        t0.append([b for _, b in rounded])
    public_key = rho + b"".join(_pack(p, 10) for p in t1)
    assert len(public_key) == m.PUBLIC_KEY_LEN
    return Key(
        seed=seed,
        rho=rho,
        k_key=k_key,
        public_key=public_key,
        tr=_h(public_key, 64),
        s1_hat=s1_hat,
        s2_hat=[m._ntt([v % Q for v in p]) for p in s2],
        t0_hat=[m._ntt([v % Q for v in p]) for p in t0],
    )


@dataclass(frozen=True)
class Attempt:
    """One iteration of the rejection loop (``kappa``), with every quantity the checks look at."""

    kappa: int
    c_tilde: bytes
    z: list[Poly]
    r0_max: int
    ct0_max: int
    hints: list[Poly]

    @property
    def z_max(self) -> int:
        return max(abs(v) for p in self.z for v in p)

    @property
    def z_max_signed(self) -> int:
        """The extreme coefficient with its sign (the largest in absolute value; the first one when tied)."""
        return max((v for p in self.z for v in p), key=abs)

    @property
    def hint_count(self) -> int:
        return sum(sum(p) for p in self.hints)

    @property
    def z_encodable(self) -> bool:
        """``gamma1 - z`` must fit in 20 bits for ``BitPack``: only a skipped z-check can make it not so."""
        return all(0 <= GAMMA1 - v < (1 << 20) for p in self.z for v in p)

    def passes(self, skip: str) -> bool:
        """True when every check not named in ``skip`` (``"z"``, ``"r0"`` or ``""``) accepts this attempt."""
        return (
            (skip == "z" or self.z_max < Z_BOUND)
            and (skip == "r0" or self.r0_max < R0_BOUND)
            and self.ct0_max < GAMMA2
            and self.hint_count <= OMEGA
            and self.z_encodable
        )


def message_digest(key: Key, message: bytes, context: bytes) -> bytes:
    """``mu = H(tr || 0 || len(ctx) || ctx || message)``: the pure, external interface."""
    return _h(key.tr + bytes([0, len(context)]) + context + message, 64)


def signing_seed(key: Key, rnd: bytes, mu: bytes) -> bytes:
    """``rho'' = H(K || rnd || mu)``."""
    return _h(key.k_key + rnd + mu, 64)


def attempt(key: Key, mu: bytes, rho2: bytes, kappa: int, *, full: bool = True) -> Attempt:
    """Iteration ``kappa`` of the loop of Algorithm 7. With ``full=False`` only ``z`` and ``c~`` are computed (the
    other fields are left at zero), which is all a search needs to find the attempts whose ``z`` is where it wants."""
    a_hat = m._expand_a(key.rho)
    y: list[Poly] = []
    for r in range(L):
        bits = int.from_bytes(_h(rho2 + (kappa + r).to_bytes(2, "little"), 640), "little")
        y.append([GAMMA1 - ((bits >> (20 * i)) & 0xFFFFF) for i in range(N)])
    y_hat = [m._ntt([v % Q for v in p]) for p in y]
    w = [_mul_acc(a_hat[r], y_hat) for r in range(K)]
    w1 = bytearray()
    for r in range(K):
        high = [_decompose(w[r][i])[0] for i in range(N)]
        w1.extend(high[i] | (high[i + 1] << 4) for i in range(0, N, 2))
    c_tilde = _h(mu + bytes(w1), m.LAMBDA_BYTES)
    c_hat = m._ntt([v % Q for v in m._sample_in_ball(c_tilde)])
    z = []
    for s in range(L):
        cs1 = m._inverse_ntt([c_hat[i] * key.s1_hat[s][i] % Q for i in range(N)])
        z.append([y[s][i] + _centered(cs1[i]) for i in range(N)])
    if not full:
        return Attempt(kappa, c_tilde, z, 0, 0, [])
    r0_max = ct0_max = 0
    hints: list[Poly] = []
    for r in range(K):
        cs2 = m._inverse_ntt([c_hat[i] * key.s2_hat[r][i] % Q for i in range(N)])
        ct0 = m._inverse_ntt([c_hat[i] * key.t0_hat[r][i] % Q for i in range(N)])
        row: Poly = []
        for i in range(N):
            low = w[r][i] - _centered(cs2[i])  # w - c*s2
            r0_max = max(r0_max, abs(_decompose(low)[1]))
            ct0_max = max(ct0_max, abs(_centered(ct0[i])))
            high_of_low = _decompose(low)[0]
            high_corrected = _decompose(low + _centered(ct0[i]))[0]  # w - c*s2 + c*t0
            row.append(int(high_corrected != high_of_low))
        hints.append(row)
    return Attempt(kappa, c_tilde, z, r0_max, ct0_max, hints)


def encode(a: Attempt) -> bytes:
    """``sigEncode``: ``c~``, the packed ``z`` (``gamma1 - z`` in 20 bits) and the hint (index slots, then counts)."""
    assert a.z_encodable and a.hint_count <= OMEGA
    z_bytes = b"".join(_pack([GAMMA1 - v for v in p], 20) for p in a.z)
    slots = bytearray(OMEGA + K)
    index = 0
    for i, row in enumerate(a.hints):
        for j, bit in enumerate(row):
            if bit:
                slots[index] = j
                index += 1
        slots[OMEGA + i] = index
    signature = a.c_tilde + z_bytes + bytes(slots)
    assert len(signature) == m.SIGNATURE_LEN
    return signature


def sign_attempt(key: Key, message: bytes, context: bytes, rnd: bytes, kappa: int, skip: str = "") -> bytes | None:
    """The signature of iteration ``kappa`` for ``rnd`` when every check but ``skip`` accepts it, else None."""
    mu = message_digest(key, message, context)
    a = attempt(key, mu, signing_seed(key, rnd, mu), kappa)
    return encode(a) if a.passes(skip) else None


def sign(key: Key, message: bytes, context: bytes, rnd: bytes, skip: str = "") -> tuple[bytes, int]:
    """``ML-DSA.Sign_internal``: the first iteration that passes every check but ``skip``; ``(signature, kappa)``.
    With ``skip=""`` the bytes are those of any conforming signer given the same ``rnd`` (the Rust crate's
    ``sign_with_randomness`` included)."""
    mu = message_digest(key, message, context)
    rho2 = signing_seed(key, rnd, mu)
    kappa = 0
    while True:
        a = attempt(key, mu, rho2, kappa)
        if a.passes(skip):
            return encode(a), kappa
        kappa += L
