"""Public-replay rules (ADR 0139, ADR 0140) that the differential corpus cannot pin by itself: layouts and tags of the
Borsh schemas, the allocation and the carried round pool, and the checks of one paid share against its round."""

import itertools
import json
import os
from pathlib import Path
from typing import Any

import pytest

from swanomaly_spec import consensus as c
from swanomaly_spec import hashing as h
from swanomaly_spec import params as p
from swanomaly_spec import schemas as s
from swanomaly_spec.replay import Replayed, ReplayError, stand_in
from swanomaly_spec.transition import BlockError, check_share, template_hash

SWNM = p.CYGNETS_PER_SWNM


def _template(**over: Any) -> dict[str, Any]:
    t: dict[str, Any] = {
        "version": p.PROTOCOL_VERSION,
        "chain_id": 3,
        "height": 5,
        "prev_hash": bytes([1]) * 32,
        "timestamp": 1_000,
        "table_id": 1011,
        "table_version": 1,
        "difficulty_bits": 12 * p.BIT_UNIT,
        "rarity_bits": 9 * p.BIT_UNIT,
        "flags": 0,
        "tx_root": bytes(32),
        "share_root": bytes(32),
        "state_root": bytes(32),
        "miner": bytes([0]) + bytes(range(20)),
    }
    return t | over


def test_header_is_265_bytes_and_the_template_is_its_first_fields() -> None:
    t = _template()
    header = t | {"trace_digest": bytes(32), "nonce": bytes(32)}
    raw = s.BLOCK_HEADER.to_bytes(header)
    assert len(raw) == 265
    assert raw.startswith(s.TEMPLATE.to_bytes(t))
    assert s.BLOCK_HEADER.from_bytes(raw) == header
    assert len(s.TEMPLATE.to_bytes(t)) == 265 - 64


def test_a_share_leaf_is_self_contained() -> None:
    leaf = {"template": _template(), "nonce": bytes(32), "trace_digest": bytes(32), "ticket": bytes(32)}
    raw = s.SHARE_LEAF.to_bytes(leaf)
    assert len(raw) == 201 + 96
    assert s.SHARE_LEAF.from_bytes(raw) == leaf
    assert s.BLOCK_BODY.to_bytes({"transactions": [], "share_payouts": [leaf]}) == (
        (0).to_bytes(4, "little") + (1).to_bytes(4, "little") + raw
    )


def test_transaction_kind_tags_follow_the_declaration_order() -> None:
    names = [
        "Transfer",
        "MultisigCreate",
        "MultisigUpdate",
        "SponsorTable",
        "RegistryUpdate",
        "MultisigRotate",
    ]
    zero_bodies: dict[str, Any] = {
        "Transfer": {"to": bytes(21), "amount": 0, "memo": b""},
        "MultisigCreate": {"policy": {"threshold": 1, "keys": [], "required": b""}},
        "MultisigUpdate": {"policy": {"threshold": 1, "keys": [], "required": b""}},
        "MultisigRotate": {"policy": {"threshold": 1, "keys": [], "required": b""}, "proofs": []},
        "SponsorTable": {"table_id": 0, "amount": 0, "duration_blocks": 0},
        "RegistryUpdate": {"action": ("Retire", {"table_id": 0})},
    }
    for tag, name in enumerate(names):
        assert s.TX_KIND.to_bytes((name, zero_bodies[name]))[0] == tag
    # The removed committee, sealing and payment transaction kinds no longer decode.
    for tag in range(len(names), 256):
        with pytest.raises(ValueError, match=r"."):
            s.TX_KIND.from_bytes(bytes([tag]) + bytes(200))


def test_the_cap_is_128_and_the_miners_hold_90_percent() -> None:
    assert p.MAX_PAID_SHARES == 128
    a = c.allocate(c.default_tokenomics(3), 10, 10 * SWNM, 1_001)
    assert (a["dev_fund"], a["winner"] - 500, a["round_pool"], a["fee_burn"], a["dust"]) == (
        SWNM,
        270_000_000,
        630_000_000,
        500,
        1,
    )
    assert a["dev_fund"] + a["dust"] + a["winner"] + a["round_pool"] + a["fee_burn"] == 10 * SWNM + 1_001


@pytest.mark.parametrize("pool", [0, 1, 630_000_000, 10 * SWNM + 7])
@pytest.mark.parametrize("paid", [None, 0, 1, 3, 128])
def test_the_round_pool_is_conserved(pool: int, paid: int | None) -> None:
    per_share, carry = c.round_payout(pool, paid)
    n = paid or 0
    assert per_share * n + carry == pool
    # ADR 0168, 0177: the divisor is max(n, SHARE_POOL_SLOTS); what is not paid is carried.
    d = max(n, p.SHARE_POOL_SLOTS)
    assert (per_share, carry) == ((0, pool) if n == 0 else (pool // d, pool - pool // d * n))


def test_stand_in_semantics() -> None:
    seed = bytes([16]) + bytes(31)
    r = stand_in(1, 1, seed, 0)
    assert r == Replayed(h.tagged_hash(h.TRACE, seed), True, True)
    assert stand_in(1, 1, bytes([15]) + bytes(31), 0).wins_block is False
    assert stand_in(1, 1, bytes([15]) + bytes(31), 0).wins_share is True
    assert stand_in(1, 1, bytes([7]) + bytes(31), 0).wins_share is False


def _share(round_template: dict[str, Any], **over: Any) -> dict[str, Any]:
    t = round_template | {"state_root": bytes([9]) * 32}
    th = template_hash(t)
    for i in itertools.count():
        nonce = i.to_bytes(32, "little")
        seed = c.attempt_seed(th, nonce)
        d = stand_in(0, 0, seed, 0).trace_digest
        if seed[0] >= 8 and c.wins_share(c.ticket(d, th), t["difficulty_bits"], t["rarity_bits"]):
            return {"template": t, "nonce": nonce, "trace_digest": d, "ticket": c.ticket(d, th)} | over
    raise AssertionError


def test_check_share_accepts_its_round_and_refuses_everything_else() -> None:
    parent = _template()
    ok = _share(parent)
    check_share(3, parent, ok, stand_in)
    bad_templates = [
        {"height": 6},
        {"prev_hash": bytes([2]) * 32},
        {"table_id": 1012},
        {"table_version": 2},
        {"difficulty_bits": 13 * p.BIT_UNIT},
        {"rarity_bits": 10 * p.BIT_UNIT},
        {"flags": 1},
        {"chain_id": 2},
        {"version": p.PROTOCOL_VERSION + 1},
    ]
    for over in bad_templates:
        with pytest.raises(BlockError, match="shares"):
            check_share(3, parent, ok | {"template": ok["template"] | over}, stand_in)
    for field in ("nonce", "trace_digest", "ticket"):
        with pytest.raises(BlockError, match="shares"):
            check_share(3, parent, ok | {field: bytes([0xEE]) * 32}, stand_in)

    def no_engine(table_id: int, version: int, seed: bytes, rarity: int) -> Replayed:
        raise ReplayError

    with pytest.raises(BlockError, match="shares"):
        check_share(3, parent, ok, no_engine)


@pytest.mark.skipif(not os.environ.get("SWANOMALY_SPEC_VECTORS"), reason="needs the corpus of `just spec-vectors`")
def test_the_corpus_reaches_the_replay_and_share_rules() -> None:
    seen: set[str] = set()
    paid_blocks = 0
    for path in sorted(Path(os.environ["SWANOMALY_SPEC_VECTORS"]).glob("*.json")):
        for step in json.loads(path.read_text())["steps"]:
            seen.add(step.get("error", "valid"))
            if step["ok"]:
                block = s.BLOCK.from_bytes(bytes.fromhex(step["block"]))
                paid_blocks += bool(block["body"]["share_payouts"])
    assert {"replay", "shares", "ticket", "state_root", "encoding"} <= seen
    assert paid_blocks > 50
