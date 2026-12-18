"""Training-only tables (ADR 0127): a registry entry with base weight 0 is valid, never drawn, and cannot be sponsored.

The node tests the same rule (`a_training_only_table_is_never_drawn_and_cannot_be_sponsored`); the differential corpus
may or may not reach it, so the executable specification is checked directly here.
"""

from typing import Any

import pytest

from swanomaly_spec import consensus as c
from swanomaly_spec import params as p
from swanomaly_spec.execution import TxError, _plan
from swanomaly_spec.state import State


def _table(table_id: int, base_weight: int, status: int = p.TABLE_ACTIVE) -> dict[str, Any]:
    entry = {
        "table_id": table_id,
        "version": 1,
        "code": b"ATM-11",
        "public_name": "test",
        "family": b"ATM",
        "sigil": 11,
        "cost_class": 0,
        "base_weight": base_weight,
        "alpha_q16": 49_152,
        "cal_min": 8 << 16,
        "cal_max": 40 << 16,
        "work_offset": 0,
        "manifest_hash": bytes(32),
        "package_hash": bytes(32),
        "calibration_commitment": bytes(32),
        "activation_height": 0,
    }
    return {"entry": entry, "status": status, "c_t": 0, "u_t": 0, "sponsored_weight": 0}


def test_weight_zero_entry_is_valid_and_weight_is_the_only_difference() -> None:
    entry = _table(1011, 100)["entry"]
    assert c.entry_ok(entry)
    assert c.entry_ok(dict(entry, base_weight=0))


def test_a_training_only_table_cannot_be_sponsored_and_a_normal_one_can() -> None:
    st = State()
    for i in range(20):
        st.set_table(_table(1011 + i, 100))
    st.set_table(_table(1099, 0))
    body = {"table_id": 1099, "amount": 288_000_000, "duration_blocks": 720}
    with pytest.raises(TxError, match="training_only_table"):
        _plan(st, 10, bytes([5]) * 32, "SponsorTable", body)
    ok = dict(body, table_id=1011)
    assert _plan(st, 10, bytes([6]) * 32, "SponsorTable", ok)
    assert p.TABLE_ACTIVE == 1
