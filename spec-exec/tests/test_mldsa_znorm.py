"""The ML-DSA-65 response-norm corpus (gate 4 of ADR 0144, finding S1) against the Python verifier.

``crates/swanomaly-crypto/tests/data/mldsa-znorm-corpus.txt`` holds signatures whose commitment-hash equation holds and
whose ``z`` sits exactly at the bound ``gamma1 - beta = 524,092`` (refused) and just under it (accepted). The Rust
tests (``crates/swanomaly-crypto/tests/mldsa_znorm.rs``) run the same file through libcrux-ml-dsa and fips204: the three
verifiers must agree on every case. This file also proves the corpus is sensitive (an off-by-one bound is caught) and
that it is reproducible from the test-only signer.
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path

import mldsa_signer as s
import pytest

from swanomaly_spec import mldsa

CORPUS = Path(__file__).resolve().parents[2] / "crates/swanomaly-crypto/tests/data/mldsa-znorm-corpus.txt"


@dataclass(frozen=True)
class Case:
    label: str
    kind: str
    expect: bool
    max_z: int
    rnd: bytes
    kappa: int
    signature: bytes


def _load() -> tuple[bytes, bytes, bytes, bytes, list[Case]]:
    seed = public_key = context = message = b""
    cases: list[Case] = []
    for line in CORPUS.read_text().splitlines():
        f = line.split(" ")
        match f[0]:
            case "SEED":
                seed = bytes.fromhex(f[1])
            case "PK":
                public_key = bytes.fromhex(f[1])
            case "CONTEXT":
                context = bytes.fromhex(f[1])
            case "M":
                message = bytes.fromhex(f[1])
            case "C":
                cases.append(
                    Case(f[1], f[2], f[3] == "1", int(f[4]), bytes.fromhex(f[5]), int(f[6]), bytes.fromhex(f[7]))
                )
    return seed, public_key, context, message, cases


SEED, PUBLIC_KEY, CONTEXT, MESSAGE, CASES = _load()


def _z_max(signature: bytes) -> int:
    z = signature[mldsa.LAMBDA_BYTES : mldsa.LAMBDA_BYTES + mldsa.L * mldsa.Z_POLY_LEN]
    return max(
        abs(mldsa.GAMMA1 - v)
        for i in range(mldsa.L)
        for v in mldsa._unpack(z[mldsa.Z_POLY_LEN * i : mldsa.Z_POLY_LEN * (i + 1)], 20)
    )


def test_the_corpus_covers_the_boundary() -> None:
    z = {c.label: c for c in CASES if c.kind == "Z"}
    assert [c.max_z for c in CASES if c.kind == "Z" and c.expect][:3] == [524090, 524091, 524091]
    assert {c.max_z for c in z.values()} >= {524090, 524091, 524092, 524093, 524287, 524288}
    assert any(c.kind == "R" and c.expect for c in CASES) and any(c.kind == "R" and not c.expect for c in CASES)
    assert any(c.kind == "F" for c in CASES)


def test_the_signer_derives_the_public_key_of_the_seed() -> None:
    assert s.keygen(SEED).public_key == PUBLIC_KEY


@pytest.mark.parametrize("case", CASES, ids=lambda c: c.label)
def test_the_python_verifier_agrees_with_the_rule(case: Case) -> None:
    assert _z_max(case.signature) == case.max_z
    if case.kind == "Z":
        assert case.expect == (case.max_z <= s.Z_BOUND - 1), "the file states the FIPS 204 rule"
    assert mldsa.verify(PUBLIC_KEY, MESSAGE, CONTEXT, case.signature) is case.expect


@pytest.mark.parametrize("case", CASES, ids=lambda c: c.label)
def test_every_case_regenerates_from_its_randomness(case: Case) -> None:
    key = s.keygen(SEED)
    skip = {"Z": "z", "R": "r0", "F": ""}[case.kind]
    assert s.sign_attempt(key, MESSAGE, CONTEXT, case.rnd, case.kappa, skip) == case.signature


def test_a_wrong_bound_is_caught(monkeypatch: pytest.MonkeyPatch) -> None:
    """The point of the corpus: a bound off by one, or no bound at all, disagrees with the expected verdicts."""
    z_cases = [c for c in CASES if c.kind == "Z"]

    def wrong(beta: int) -> list[str]:
        monkeypatch.setattr(mldsa, "BETA", beta)
        return [c.label for c in z_cases if mldsa.verify(PUBLIC_KEY, MESSAGE, CONTEXT, c.signature) is not c.expect]

    assert wrong(196) == [], "the real bound: bound is 524,092"
    assert wrong(195) == ["z-refuse-524092-pos", "z-refuse-524092-neg"], "bound 524,093: 524,092 slips through"
    assert wrong(197) == ["z-accept-524091-pos", "z-accept-524091-neg"], "bound 524,091: 524,091 is wrongly refused"
    # No bound at all: every case of kind Z verifies, so its refusal is owed to the norm check alone.
    assert [c.label for c in z_cases if not c.expect] == wrong(-1)


def test_the_conforming_signer_makes_valid_signatures() -> None:
    key = s.keygen(SEED)
    signature, _ = s.sign(key, b"another message", CONTEXT, bytes(32))
    assert mldsa.verify(key.public_key, b"another message", CONTEXT, signature)
