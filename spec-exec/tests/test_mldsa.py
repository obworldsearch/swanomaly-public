"""The Python ML-DSA-65 verifier against the NIST ACVP cases kept for the Rust crate (ADR 0134)."""

from __future__ import annotations

from pathlib import Path

import pytest

from swanomaly_spec import mldsa

VECTORS = Path(__file__).resolve().parents[2] / "crates/swanomaly-crypto/tests/data/ml-dsa-65-acvp.txt"


def _unhex(s: str) -> bytes:
    return b"" if s == "-" else bytes.fromhex(s)


def _verification_cases() -> list[tuple[bytes, bytes, bytes, bytes, bool]]:
    cases = []
    for line in VECTORS.read_text().splitlines():
        if line.startswith("V "):
            f = line.split(" ")
            cases.append((_unhex(f[2]), _unhex(f[3]), _unhex(f[4]), _unhex(f[5]), f[6] == "1"))
    return cases


def test_nist_verification_cases() -> None:
    cases = _verification_cases()
    assert len(cases) == 15
    assert any(c[4] for c in cases) and not all(c[4] for c in cases), "both accepts and rejects are covered"
    for n, (pk, msg, ctx, sig, expected) in enumerate(cases):
        assert mldsa.verify(pk, msg, ctx, sig) is expected, f"sigVer case {n}"


def test_a_valid_signature_fails_when_anything_changes() -> None:
    valid = next(c for c in _verification_cases() if c[4])
    pk, msg, ctx, sig, _ = valid
    assert mldsa.verify(pk, msg, ctx, sig)
    assert not mldsa.verify(pk, msg + b"x", ctx, sig), "message"
    assert not mldsa.verify(pk, msg, ctx + b"x", sig), "context"
    assert not mldsa.verify(pk, msg, ctx, sig[:-1] + bytes([sig[-1] ^ 1])), "hint byte"
    assert not mldsa.verify(pk, msg, ctx, bytes([sig[0] ^ 1]) + sig[1:]), "challenge hash"
    assert not mldsa.verify(pk, msg, ctx, sig[:100] + bytes([sig[100] ^ 1]) + sig[101:]), "z"
    assert not mldsa.verify(bytes([pk[0] ^ 1]) + pk[1:], msg, ctx, sig), "public key"
    assert not mldsa.verify(pk, msg, ctx, sig[:-1]), "length"
    assert not mldsa.verify(pk, msg, b"c" * 256, sig), "context longer than 255 bytes"


@pytest.mark.parametrize("pk_len,sig_len", [(1952, 3309), (1951, 3309), (1952, 3310), (0, 0)])
def test_lengths(pk_len: int, sig_len: int) -> None:
    assert not mldsa.verify(bytes(pk_len), b"", b"", bytes(sig_len))
