"""Generator of ``crates/swanomaly-crypto/tests/data/mldsa-znorm-corpus.txt`` (gate 4 of ADR 0144, finding S1).

Run it from ``spec-exec``::

    uv run --frozen python tests/gen_mldsa_znorm_corpus.py            # rewrites the file
    uv run --frozen python tests/gen_mldsa_znorm_corpus.py --check    # fails when the file is not what this makes

It is deterministic (no clock, no system randomness): the same code gives the same bytes. It uses the TEST-ONLY signer
of ``mldsa_signer.py`` and the independent verifier of ``swanomaly_spec.mldsa``. It is not collected by pytest.
"""

from __future__ import annotations

import argparse
import hashlib
import sys
from pathlib import Path

import mldsa_signer as s

from swanomaly_spec import mldsa

CORPUS = Path(__file__).resolve().parents[2] / "crates/swanomaly-crypto/tests/data/mldsa-znorm-corpus.txt"
KEY_SEED = bytes([0x5A]) * 32
CONTEXT = b"swanomaly/v1/tx-ml-dsa-65"
MESSAGE = b"swanomaly ML-DSA-65 z-norm corpus"
ATTEMPTS_PER_RND = 8  # iterations kappa = 0, 5, 10, ... tried for each randomness
SEARCH_LIMIT = 20_000  # randomness values tried at most, per case

# (label, expected verdict, max|z| wanted: an exact value, or a minimum as ("min", n), sign wanted or 0 for either)
Z_CASES: list[tuple[str, int, int | tuple[str, int], int]] = [
    ("z-accept-524090-pos", 1, 524090, 1),
    ("z-accept-524091-pos", 1, 524091, 1),
    ("z-accept-524091-neg", 1, 524091, -1),
    ("z-refuse-524092-pos", 0, 524092, 1),
    ("z-refuse-524092-neg", 0, 524092, -1),
    ("z-refuse-524093-pos", 0, 524093, 1),
    ("z-refuse-natural-large", 0, ("min", 524150), 0),
    ("z-refuse-524287-neg", 0, 524287, -1),
    ("z-refuse-524288-pos", 0, 524288, 1),
]

HEADER = """\
# ML-DSA-65 response-norm corpus (gate 4 of ADR 0144, finding S1). TEST DATA, deterministic, generated; do not edit.
#
# Why: a verifier must refuse a signature whose z has max|z| >= gamma1 - beta = 524,288 - 196 = 524,092 and accept
# max|z| <= 524,091 (FIPS 204 Algorithm 8, line 13). Corrupting z of an ordinary signature also breaks the
# commitment-hash equation, so the existing tests cannot see a wrong bound. Each signature below was made by a FIPS 204
# signer that skips exactly one rejection check (spec-exec/tests/mldsa_signer.py), so that its hash equation holds and
# the only open question is the check on z (or, for kind R, none).
#
# Generator: spec-exec/tests/gen_mldsa_znorm_corpus.py (`uv run --frozen python tests/gen_mldsa_znorm_corpus.py`;
# add `--check` to verify that this file is what it makes). Key: the throwaway seed 5a*32. Context:
# swanomaly/v1/tx-ml-dsa-65. Message: the bytes on the M line. Case i is the signature of iteration `kappa` of the
# signing loop for signing randomness `rnd`, so it regenerates in a single attempt.
#
# Lines:
#   SEED <hex 32 bytes>   key seed       PK <hex 1952 bytes>   its public key
#   CONTEXT <hex>         context        M <hex>               message
#   C <label> <kind> <expect> <maxz> <rnd hex 32> <kappa> <signature hex 3309>
# kind Z: the z-norm check skipped (every other check applied). expect is 1 iff maxz <= 524,091 (the rule; every test
#         asserts it).
# kind R: the low-bits check (||r0|| < gamma2 - beta) skipped. The verifier does not perform it, so the verdict is
#         whatever the hash equation says (expect is the verdict of the Python verifier; libcrux and fips204 must
#         agree).
# kind F: the ordinary, conforming signer (every check): it must verify, and the Rust signer must produce these bytes.
# maxz is the largest |z| coefficient of the signature as written in its bytes.
"""


def hexs(b: bytes) -> str:
    return b.hex()


def rnd_of(n: int) -> bytes:
    return hashlib.sha3_256(b"swanomaly/mldsa-znorm-corpus/" + n.to_bytes(4, "big")).digest()


def z_max_of(signature: bytes) -> int:
    """max|z| read back from the signature bytes (independent of the signer's own bookkeeping)."""
    z = signature[mldsa.LAMBDA_BYTES : mldsa.LAMBDA_BYTES + mldsa.L * mldsa.Z_POLY_LEN]
    return max(
        abs(mldsa.GAMMA1 - v)
        for i in range(mldsa.L)
        for v in mldsa._unpack(z[mldsa.Z_POLY_LEN * i : mldsa.Z_POLY_LEN * (i + 1)], 20)
    )


def matches(max_abs: int, signed: int, want: int | tuple[str, int], sign: int) -> bool:
    ok = max_abs >= want[1] if isinstance(want, tuple) else max_abs == want
    return ok and (sign == 0 or (signed > 0) == (sign > 0))


def find_z_case(
    key: s.Key, mu: bytes, taken: set[tuple[int, int]], want: int | tuple[str, int], sign: int
) -> tuple[int, int]:
    for n in range(SEARCH_LIMIT):
        rho2 = s.signing_seed(key, rnd_of(n), mu)
        for j in range(ATTEMPTS_PER_RND):
            kappa = j * s.L
            if (n, kappa) in taken:
                continue
            lite = s.attempt(key, mu, rho2, kappa, full=False)
            if not matches(lite.z_max, lite.z_max_signed, want, sign):
                continue
            if s.attempt(key, mu, rho2, kappa).passes("z"):
                return n, kappa
    raise SystemExit(f"no attempt found for {want} {sign}")


def find_r_cases(key: s.Key, mu: bytes, holds: bool, count: int) -> list[tuple[int, int]]:
    """Attempts that fail only the low-bits check, whose hash equation holds (``holds``) or not."""
    found: list[tuple[int, int]] = []
    for n in range(SEARCH_LIMIT):
        rho2 = s.signing_seed(key, rnd_of(n), mu)
        for j in range(ATTEMPTS_PER_RND):
            kappa = j * s.L
            a = s.attempt(key, mu, rho2, kappa)
            if (
                a.r0_max >= s.R0_BOUND
                and a.passes("r0")
                and mldsa.verify(key.public_key, MESSAGE, CONTEXT, s.encode(a)) == holds
            ):
                found.append((n, kappa))
                if len(found) == count:
                    return found
    raise SystemExit("not enough low-bits cases")


def build() -> str:
    key = s.keygen(KEY_SEED)
    mu = s.message_digest(key, MESSAGE, CONTEXT)
    lines = [
        f"SEED {hexs(KEY_SEED)}",
        f"PK {hexs(key.public_key)}",
        f"CONTEXT {hexs(CONTEXT)}",
        f"M {hexs(MESSAGE)}",
    ]
    taken: set[tuple[int, int]] = set()

    def emit(label: str, kind: str, expect: int, n: int, kappa: int, skip: str) -> None:
        signature = s.sign_attempt(key, MESSAGE, CONTEXT, rnd_of(n), kappa, skip)
        assert signature is not None
        verdict = mldsa.verify(key.public_key, MESSAGE, CONTEXT, signature)
        if kind == "R":
            expect = int(verdict)
        assert verdict == bool(expect), f"{label}: the Python verifier says {verdict}, expected {bool(expect)}"
        maxz = z_max_of(signature)
        if kind == "Z":
            assert (maxz <= 524091) == bool(expect), label
        lines.append(f"C {label} {kind} {expect} {maxz} {rnd_of(n).hex()} {kappa} {signature.hex()}")
        taken.add((n, kappa))

    for label, expect, want, sign in Z_CASES:
        n, kappa = find_z_case(key, mu, taken, want, sign)
        emit(label, "Z", expect, n, kappa, "z")
    r_accept = find_r_cases(key, mu, True, 2)
    r_refuse = find_r_cases(key, mu, False, 2)
    for i, (n, kappa) in enumerate(r_accept):
        emit(f"r0-hash-holds-{i}", "R", 1, n, kappa, "r0")
    for i, (n, kappa) in enumerate(r_refuse):
        emit(f"r0-hash-breaks-{i}", "R", 0, n, kappa, "r0")
    for i in range(2):
        rnd_n = 1_000_000 + i
        signature, kappa = s.sign(key, MESSAGE, CONTEXT, rnd_of(rnd_n))
        assert mldsa.verify(key.public_key, MESSAGE, CONTEXT, signature)
        lines.append(f"C conforming-{i} F 1 {z_max_of(signature)} {rnd_of(rnd_n).hex()} {kappa} {signature.hex()}")
    return HEADER + "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="fail unless the checked-in file is what this makes")
    text = build()
    if parser.parse_args().check:
        if CORPUS.read_bytes() != text.encode():
            sys.exit(f"{CORPUS} is not what the generator makes")
        print("corpus is up to date")
    else:
        CORPUS.write_bytes(text.encode())  # bytes: LF on every platform
        print(f"wrote {CORPUS} ({len(text)} bytes)")


if __name__ == "__main__":
    main()
