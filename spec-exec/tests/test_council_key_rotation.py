"""A founder policy is replaced only with proof that every new key signs, and never goes below two signatures with a
spare key (ADR 0176); the node tests the same rules (`crates/swanomaly-state/src/council_tests/key_rotation.rs`)."""

import hashlib
import random
from typing import Any

import pytest

from swanomaly_spec import consensus as c
from swanomaly_spec import crypto, genesis
from swanomaly_spec import hashing as h
from swanomaly_spec import params as p
from swanomaly_spec import schemas as s
from swanomaly_spec.execution import (
    FOUNDER_ACCOUNTS,
    TABLE_COUNCIL,
    TxError,
    apply,
    founder_policy_floor,
    key_rotation_message,
    rotation_allowed,
    tx_id,
)
from swanomaly_spec.state import State

CHAIN = 3
FEE = 1_000_000


def _expand(seed: int) -> tuple[int, bytes, bytes]:
    digest = hashlib.sha512(bytes([seed]) * 32).digest()
    scalar = (int.from_bytes(digest[:32], "little") & ((1 << 254) - 8)) | (1 << 254)
    point = crypto._mul(scalar, crypto.BASE)
    return scalar, digest[32:], _compress(point)


def _compress(point: crypto.Point) -> bytes:
    inverse = pow(point[2], crypto.P - 2, crypto.P)
    x, y = point[0] * inverse % crypto.P, point[1] * inverse % crypto.P
    return (y | ((x & 1) << 255)).to_bytes(32, "little")


def public(seed: int) -> tuple[str, bytes]:
    return ("Ed25519", _expand(seed)[2])


def sign(seed: int, message: bytes) -> tuple[str, bytes]:
    """RFC 8032 signing, for the tests only (the specification itself only verifies)."""
    scalar, prefix, key = _expand(seed)
    r = int.from_bytes(hashlib.sha512(prefix + message).digest(), "little") % crypto.L
    big_r = _compress(crypto._mul(r, crypto.BASE))
    k = int.from_bytes(hashlib.sha512(big_r + key + message).digest(), "little") % crypto.L
    return ("Ed25519", big_r + ((r + k * scalar) % crypto.L).to_bytes(32, "little"))


def policy(threshold: int, members: list[int], required: bytes = b"") -> dict[str, Any]:
    return {"threshold": threshold, "keys": [public(m) for m in members], "required": required}


def proofs(sender: bytes, nonce: int, new: dict[str, Any], members: list[int]) -> list[tuple[str, bytes]]:
    message = key_rotation_message(CHAIN, sender, nonce, new)
    return [sign(m, message) for m in members]


def signed(sender: bytes, nonce: int, kind: tuple[str, Any], signers: list[tuple[int, int]]) -> dict[str, Any]:
    tx = {"chain_id": CHAIN, "sender": sender, "nonce": nonce, "fee": FEE, "kind": kind}
    ident = tx_id(tx)
    signatures = [{"key_index": i, "key": public(m), "signature": sign(m, ident)} for i, m in signers]
    return {"tx": tx, "signatures": signatures}


def founders_state() -> State:
    state = State()
    # The vesting account reads these to know what it may spend outside a sponsorship.
    state.put(s.KIND_TOKENOMICS, b"", s.TOKENOMICS, c.default_tokenomics(CHAIN))
    state.put(s.KIND_FOUNDER_VESTING, b"", s.FOUNDER_VESTING, {"window_amount": 0, "weight": 0, "sponsored": 0})
    for account in FOUNDER_ACCOUNTS:
        state.set_account(account, {"balance": 10**12, "nonce": 0, "multisig": policy(2, [1, 2, 3]), "vesting": None})
    return state


def rotate(state: State, sender: bytes, new: dict[str, Any], given: list[tuple[str, bytes]], nonce: int = 0) -> None:
    kind = ("MultisigRotate", {"policy": new, "proofs": given})
    apply(state, CHAIN, 1, signed(sender, nonce, kind, [(0, 1), (1, 2)]))


def current(state: State, sender: bytes) -> dict[str, Any]:
    on_chain: dict[str, Any] = state.account(sender)["multisig"]
    return on_chain


def test_the_test_signer_agrees_with_the_verifier() -> None:
    message = h.tagged_hash(h.TX, b"x")
    assert crypto.ed25519_verify_strict(public(5)[1], message, sign(5, message)[1])


@pytest.mark.parametrize("account", FOUNDER_ACCOUNTS)
def test_a_replacement_with_every_proof_is_accepted(account: bytes) -> None:
    state = founders_state()
    new = policy(2, [1, 2, 4])
    rotate(state, account, new, proofs(account, 0, new, [1, 2, 4]))
    assert s.MULTISIG_POLICY.to_bytes(current(state, account)) == s.MULTISIG_POLICY.to_bytes(new)


def test_a_new_key_that_cannot_sign_is_never_installed() -> None:
    state = founders_state()
    new = policy(2, [1, 2, 4])
    good = proofs(TABLE_COUNCIL, 0, new, [1, 2, 4])
    cases = [
        (good[:2], "invalid_policy"),
        ([*good, good[0]], "invalid_policy"),
        ([good[1], good[0], good[2]], "invalid_signature"),
        (proofs(TABLE_COUNCIL, 1, new, [1, 2, 4]), "invalid_signature"),
        (proofs(FOUNDER_ACCOUNTS[1], 0, new, [1, 2, 4]), "invalid_signature"),
    ]
    for given, code in cases:
        with pytest.raises(TxError, match=code):
            rotate(state, TABLE_COUNCIL, new, given)
    assert len(current(state, TABLE_COUNCIL)["keys"]) == 3
    rotate(state, TABLE_COUNCIL, new, good)


@pytest.mark.parametrize(
    "new,members",
    [
        (policy(1, [1, 2, 3]), [1, 2, 3]),
        (policy(2, [1, 2]), [1, 2]),
        (policy(3, [1, 2, 3]), [1, 2, 3]),
        (policy(2, [1, 2, 3], b"\x00"), [1, 2, 3]),
    ],
)
def test_weak_policies_are_refused(new: dict[str, Any], members: list[int]) -> None:
    with pytest.raises(TxError, match="invalid_policy"):
        rotate(founders_state(), TABLE_COUNCIL, new, proofs(TABLE_COUNCIL, 0, new, members))


def test_the_old_path_is_refused_and_one_key_moves_nothing() -> None:
    state = founders_state()
    for account in FOUNDER_ACCOUNTS:
        update = ("MultisigUpdate", {"policy": policy(2, [1, 2, 4])})
        with pytest.raises(TxError, match="invalid_policy"):
            apply(state, CHAIN, 1, signed(account, 0, update, [(0, 1), (1, 2)]))
    new = policy(2, [7, 8, 9])
    kind = ("MultisigRotate", {"policy": new, "proofs": proofs(TABLE_COUNCIL, 0, new, [7, 8, 9])})
    with pytest.raises(TxError, match="unauthorised"):
        apply(state, CHAIN, 1, signed(TABLE_COUNCIL, 0, kind, [(0, 1)]))


def hybrid_key(ed: int, ml: int) -> tuple[str, dict[str, bytes]]:
    """The shape only: the floor compares the halves, it does not verify them."""
    return ("Hybrid", {"ed25519": public(ed)[1], "ml_dsa_65": bytes([ml]) * 1952})


def test_hybrid_keys_are_never_replaced_by_keys_without_the_post_quantum_half() -> None:
    hybrid: dict[str, Any] = {"threshold": 2, "required": b"", "keys": [hybrid_key(i, i) for i in (31, 32, 33)]}
    plain = policy(2, [1, 2, 3])
    assert rotation_allowed(plain, hybrid) and rotation_allowed(plain, plain) and rotation_allowed(hybrid, hybrid)
    assert not rotation_allowed(hybrid, plain)
    mixed = dict(hybrid, keys=[*hybrid["keys"][:2], public(1)])
    assert not rotation_allowed(hybrid, mixed)


@pytest.mark.parametrize(
    "keys",
    [
        # An Ed25519 key beside a hybrid key with the same Ed25519 half.
        [hybrid_key(31, 31), public(32), public(31)],
        # One ML-DSA half under two Ed25519 halves, and one Ed25519 half over two ML-DSA halves.
        [hybrid_key(31, 31), hybrid_key(32, 31), hybrid_key(33, 33)],
        [hybrid_key(31, 31), hybrid_key(32, 32), hybrid_key(31, 34)],
    ],
)
def test_entries_built_on_one_secret_are_refused(keys: list[tuple[str, Any]]) -> None:
    assert not founder_policy_floor({"threshold": 2, "required": b"", "keys": keys})


@pytest.mark.parametrize("seed", range(12))
def test_a_founder_account_always_survives_one_lost_or_stolen_key(seed: int) -> None:
    rng = random.Random(seed)
    state = founders_state()
    members, threshold, nonce = [1, 2, 3], 2, 0
    for _ in range(5):
        new_members = sorted(rng.sample(range(1, 8), rng.randint(1, 5)))
        new_threshold = rng.randrange(0, 6)
        new = policy(new_threshold, new_members)
        spoiled = rng.random() < 0.2
        given = proofs(TABLE_COUNCIL, nonce + spoiled, new, new_members)
        kind = ("MultisigRotate", {"policy": new, "proofs": given})
        signers = list(enumerate(members[:threshold]))
        expected = not spoiled and new_threshold >= 2 and len(new_members) > new_threshold
        try:
            apply(state, CHAIN, 1, signed(TABLE_COUNCIL, nonce, kind, signers))
            assert expected
            members, threshold, nonce = new_members, new_threshold, nonce + 1
        except TxError:
            assert not expected
        on_chain = current(state, TABLE_COUNCIL)
        assert on_chain["threshold"] >= 2 and len(on_chain["keys"]) > on_chain["threshold"]


def genesis_file(network: str, council: tuple[int, list[int]], dev_fund: tuple[int, list[int]]) -> dict[str, Any]:
    """A minimal genesis file of one table: enough for `genesis.build` to reach the founder policies."""

    def founder(x: tuple[int, list[int]]) -> dict[str, Any]:
        return {"threshold": x[0], "keys": [public(m)[1].hex() for m in x[1]], "required": []}

    table = {
        "table_id": (p.FAMILIES.index("SWX") + 1) * 1000 + 1,
        "version": 1,
        "code": "SWX-01",
        "public_name": "one table",
        "family": "SWX",
        "sigil": 0,
        "cost_class": "S",
        "base_weight": 100,
        "alpha_q16": 1 << 16,
        "cal_min": 0,
        "cal_max": p.CAL_STEP,
        "manifest_hash": "11" * 32,
        "package_hash": "22" * 32,
        "calibration_commitment": "33" * 32,
    }
    return {
        "network": network,
        "timestamp": 1_000_000,
        "bitcoin_block_hash": "44" * 32,
        "initial_difficulty_bits": p.L_MIN,
        "tables": [table],
        "allocations": [],
        "table_council_policy": founder(council),
        "dev_fund_policy": founder(dev_fund),
    }


@pytest.mark.parametrize(
    "weak",
    [(1, [1, 2, 3]), (3, [1, 2, 3]), (2, [1, 2])],
    ids=["one signature", "no spare key", "two of two"],
)
def test_a_mainnet_genesis_refuses_a_founder_policy_below_the_floor(weak: tuple[int, list[int]]) -> None:
    sound = (2, [1, 2, 3])
    genesis.build(genesis_file("mainnet", sound, sound))
    for council, dev_fund in ((weak, sound), (sound, weak)):
        with pytest.raises(genesis.GenesisError, match="weak founder policy"):
            genesis.build(genesis_file("mainnet", council, dev_fund))
        # A devnet or testnet file is not held to the floor.
        genesis.build(genesis_file("devnet", council, dev_fund))


def test_a_mainnet_genesis_refuses_a_required_key_and_a_shared_key_half() -> None:
    sound = (2, [1, 2, 3])
    required = genesis_file("mainnet", sound, sound)
    required["table_council_policy"]["required"] = [0]
    shared = genesis_file("mainnet", sound, sound)
    # The third key is a hybrid key on the Ed25519 half of the first: one secret under two entries.
    shared["table_council_policy"]["keys"][2] = "hybrid:" + public(1)[1].hex() + "07" * 1952
    for doc in (required, shared):
        with pytest.raises(genesis.GenesisError, match="weak founder policy"):
            genesis.build(doc)
