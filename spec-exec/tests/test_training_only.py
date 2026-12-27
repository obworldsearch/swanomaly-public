"""Training-only tables (ADR 0127): a registry entry with base weight 0 is valid, never drawn, and cannot be sponsored.

The node tests the same rule (`a_training_only_table_is_never_drawn_and_cannot_be_sponsored`); the differential corpus
may or may not reach it, so the executable specification is checked directly here.
"""

from typing import Any

import pytest

from swanomaly_spec import consensus as c
from swanomaly_spec import params as p
from swanomaly_spec import schemas as s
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


def test_a_training_only_model_table_cannot_be_given_a_draw_weight() -> None:
    st = State()
    st.set_table(_table(1011, 100))
    tess = _table(8010, 0)
    tess["entry"].update(code=b"SPA-10", family=b"SPA", sigil=10)
    st.set_table(tess)
    model = {
        "task_version": 2,
        "version": 0,
        "dim": 2,
        "hidden": 0,
        "params": {"k": 1, "h": 1, "lr_q16": 1, "clip": 1, "baseline_q16": 0},
        "weights": [0, 0, 0],
    }
    st.put(s.KIND_MODEL, (8010).to_bytes(4, "little"), s.MODEL_RECORD, model)

    def action(name: str, table_id: int, weight: int) -> dict[str, Any]:
        if name == "Upgrade":
            current = st.table(table_id)
            assert current is not None
            entry = dict(current["entry"], base_weight=weight, version=2, activation_height=100_000)
            return {"action": (name, entry)}
        return {"action": (name, {"table_id": table_id, "base_weight": weight, "activation_height": 100_000})}

    for refused in (action("Reweight", 8010, 80), action("Upgrade", 8010, 80)):
        with pytest.raises(TxError, match="training_only_table"):
            _plan(st, 10, bytes([7]) * 32, "RegistryUpdate", refused)
    # No Upgrade passes at all (ADR 0174), even one that keeps the weight at 0; a Reweight of a drawn table stands.
    with pytest.raises(TxError, match="invalid_registry_action"):
        _plan(st, 10, bytes([8]) * 32, "RegistryUpdate", action("Upgrade", 8010, 0))
    assert _plan(st, 10, bytes([8]) * 32, "RegistryUpdate", action("Reweight", 1011, 80))
