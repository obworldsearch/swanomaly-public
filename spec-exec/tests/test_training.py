"""The training step of a block (ADR 0142): the rules around the trainer oracle, and the integer model.

- The seeds, the Borsh layouts of the new state entries and the step in `train_block` (not before the start, only on a
  table with a model, the version counter, the held-out window and its close every 720 blocks, the errors).
- The golden vectors of `crates/swanomaly-mined-train/golden/train-v1.json` (examples, gradient hashes, eight
  consecutive steps on both layouts and the held-out sums, for each of the eight AI tables) recomputed from the
  examples by the Python port of the integer network. The simulators that give the examples stay an oracle; the
  arithmetic is checked in two independent implementations.
"""

import json
from pathlib import Path
from typing import Any

import pytest

from swanomaly_spec import hashing as h
from swanomaly_spec import params as p
from swanomaly_spec import schemas as s
from swanomaly_spec import train as tr
from swanomaly_spec import train_model as m
from swanomaly_spec.state import State
from swanomaly_spec.transition import BlockError, Chain, train_block

GOLDEN = Path(__file__).resolve().parents[2] / "crates" / "swanomaly-mined-train" / "golden" / "train-v1.json"
PARAMS = {"k": 4, "h": 2, "lr_q16": 32_768, "clip": 262_144, "baseline_q16": 6_554}


def test_the_seeds_are_domain_separated_fixed_width_hashes() -> None:
    parent, height, table = bytes([0x11]) * 32, 1_234, 1_003

    def body(i: int) -> bytes:
        return parent + height.to_bytes(8, "little") + table.to_bytes(4, "little") + i.to_bytes(4, "little")

    for i in (0, 1, 31):
        assert tr.train_seed(parent, height, table, i) == h.tagged_hash("swanomaly/v1/train", body(i))
        assert tr.heldout_seed(parent, height, table, i) == h.tagged_hash("swanomaly/v1/heldout", body(i))
    assert tr.train_seed(parent, height, table, 0) != tr.heldout_seed(parent, height, table, 0)
    # The byte-for-byte agreement with the node is checked by the differential corpus (test_differential.py).


def test_the_new_entries_have_the_borsh_layout_of_the_adr() -> None:
    record = {
        "task_version": 1,
        "version": 7,
        "dim": 3,
        "hidden": 0,
        "params": PARAMS,
        "weights": [1, -2, 3, -4],
    }
    raw = s.MODEL_RECORD.to_bytes(record)
    expected = (
        (1).to_bytes(4, "little")
        + (7).to_bytes(8, "little")
        + (3).to_bytes(2, "little")
        + (0).to_bytes(2, "little")
        + (4).to_bytes(2, "little")
        + (2).to_bytes(2, "little")
        + (32_768).to_bytes(8, "little", signed=True)
        + (262_144).to_bytes(8, "little", signed=True)
        + (6_554).to_bytes(8, "little", signed=True)
        + (4).to_bytes(4, "little")
        + b"".join(w.to_bytes(4, "little", signed=True) for w in (1, -2, 3, -4))
    )
    assert raw == expected
    assert s.MODEL_RECORD.from_bytes(raw) == record
    held = {"window": 2, "first_version": 5, "score_num": 2**100, "baseline_num": 9, "n": 8, "frozen": None}
    assert len(s.HELDOUT_RECORD.to_bytes(held)) == 8 + 8 + 16 + 16 + 8 + 1
    frozen = {"window": 1, "first_version": 2, "model_version": 3, "score_num": 4, "baseline_num": 5, "n": 6}
    assert s.HELDOUT_RECORD.from_bytes(s.HELDOUT_RECORD.to_bytes(held | {"frozen": frozen}))["frozen"] == frozen
    assert (s.KIND_MODEL, s.KIND_HELDOUT, s.KIND_TRAINING_PARAMS) == (13, 14, 15)


def _chain(height: int) -> Chain:
    """A chain whose tip is block ``height - 1``: the next block is ``height``."""
    headers = [{"height": i, "timestamp": 1_000 + 120 * i} for i in range(height)]
    hashes = [bytes([i % 251, i // 251]) + bytes(30) for i in range(height)]
    return Chain(chain_id=3, genesis_hash=hashes[0], headers=headers, hashes=hashes)


def _state(start: int = 0, tables: tuple[int, ...] = (1003,), weights: tuple[int, ...] = (0, 0, 0, 0)) -> State:
    st = State()
    st.put(s.KIND_TRAINING_PARAMS, b"", s.TRAINING_PARAMS, {"start_height": start})
    for t in tables:
        record = {"task_version": 1, "version": 0, "dim": 3, "hidden": 0, "params": PARAMS, "weights": list(weights)}
        st.put(s.KIND_MODEL, t.to_bytes(4, "little"), s.MODEL_RECORD, record)
    return st


def _model(st: State, t: int) -> dict[str, Any]:
    return dict(st.get(s.KIND_MODEL, t.to_bytes(4, "little"), s.MODEL_RECORD))


def _held(st: State, t: int) -> dict[str, Any] | None:
    v = st.get(s.KIND_HELDOUT, t.to_bytes(4, "little"), s.HELDOUT_RECORD)
    return None if v is None else dict(v)


def test_the_step_runs_on_the_drawn_table_only_and_not_before_the_start() -> None:
    st = _state(start=10, tables=(1003, 1004))
    before = dict(st.entries)
    train_block(st, _chain(9), 1003, tr.stand_in)  # height 9, before the start
    assert st.entries == before
    train_block(st, _chain(10), 1005, tr.stand_in)  # height 10, a table without a model
    assert st.entries == before
    train_block(st, _chain(10), 1003, tr.stand_in)
    assert _model(st, 1003)["version"] == 1 and _model(st, 1004)["version"] == 0
    assert _model(st, 1003)["weights"] != [0, 0, 0, 0]
    assert _held(st, 1003) == {
        "window": 0,
        "first_version": 0,
        "score_num": 0,
        "baseline_num": 0,
        "n": 0,
        "frozen": None,
    }
    assert _held(st, 1004) is None
    # No training switch at all: nothing is written even for a table that has a model.
    bare = State(dict(_state(tables=(1003,)).entries))
    bare.delete(s.KIND_TRAINING_PARAMS, b"")
    snapshot = dict(bare.entries)
    train_block(bare, _chain(50), 1003, tr.stand_in)
    assert bare.entries == snapshot


def test_the_request_is_what_the_chain_derives() -> None:
    st = _state(weights=(5, -6, 7, 8))
    chain = _chain(800)
    seen: list[tr.TrainRequest] = []

    def spy(r: tr.TrainRequest) -> tr.Trained:
        seen.append(r)
        return tr.stand_in(r)

    train_block(st, chain, 1003, spy)
    (r,) = seen
    parent = chain.hashes[-1]
    anchor = chain.hashes[800 - 720]
    assert r.train_seeds == tuple(tr.train_seed(parent, 800, 1003, i) for i in range(PARAMS["k"]))
    assert r.heldout_seeds == tuple(tr.heldout_seed(anchor, 800, 1003, j) for j in range(PARAMS["h"]))
    assert (r.table_id, r.task_version, r.dim, r.hidden, r.weights, r.params) == (1003, 1, 3, 0, (5, -6, 7, 8), PARAMS)
    # Below height 720 there is no held-out seed.
    seen.clear()
    train_block(_state(), _chain(719), 1003, spy)
    assert seen[0].heldout_seeds == ()


def test_the_window_accumulates_and_closes_with_the_last_block_of_720() -> None:
    answers: list[tr.Trained] = []

    def spy(r: tr.TrainRequest) -> tr.Trained:
        answers.append(tr.stand_in(r))
        return answers[-1]

    st = _state(tables=(1003, 1004))
    total = [0, 0, 0]
    for height in range(720, 1_440):
        before = _model(st, 1003)["version"]
        train_block(st, _chain(height), 1003, spy)
        total = [total[0] + answers[-1].score_num, total[1] + answers[-1].baseline_num, total[2] + answers[-1].n]
        held = _held(st, 1003)
        assert held is not None
        if height < 1_439:
            assert held["window"] == 1 and held["frozen"] is None and held["n"] == PARAMS["h"] * (height - 719)
        assert _model(st, 1003)["version"] == before + 1
    # The last block of the window froze it, for the model that has a record, and opened window 2.
    held = _held(st, 1003)
    assert held is not None and held["frozen"] is not None
    assert (held["window"], held["n"], held["score_num"], held["baseline_num"]) == (2, 0, 0, 0)
    f = dict(held["frozen"])
    assert (f["window"], f["n"], f["model_version"]) == (1, PARAMS["h"] * 720, _model(st, 1003)["version"])
    assert f["first_version"] == _model(st, 1003)["version"] - 720
    assert [f["score_num"], f["baseline_num"], f["n"]] == [total[0], total[1], PARAMS["h"] * 720]
    # A table that was never drawn has no window record, and the model keeps no record of a window it did not score.
    assert _held(st, 1004) is None


def test_a_window_without_scored_run_freezes_nothing() -> None:
    st = _state()
    for height in range(1, 720):  # window 0: no held-out seed below height 720
        train_block(st, _chain(height), 1003, tr.stand_in)
    held = _held(st, 1003)
    assert held is not None
    assert (held["window"], held["n"], held["frozen"]) == (1, 0, None)


def test_a_trainer_that_fails_or_answers_badly_makes_the_block_invalid() -> None:
    def fails(_: tr.TrainRequest) -> tr.Trained:
        raise tr.TrainError

    def wrong_length(r: tr.TrainRequest) -> tr.Trained:
        return tr.Trained((*r.weights, 0), 0, 0, 0)

    def scores_too_much(r: tr.TrainRequest) -> tr.Trained:
        return tr.Trained(r.weights, 1, 1, len(r.heldout_seeds) + 1)

    for bad in (fails, wrong_length, scores_too_much):
        st = _state()
        before = dict(st.entries)
        with pytest.raises(BlockError, match="train"):
            train_block(st, _chain(800), 1003, bad)
        # Nothing was committed to the state before the failure.
        assert st.entries == before


# ---- the integer network, against the golden vectors of the Rust build ----


def _golden() -> dict[str, Any]:
    doc: dict[str, Any] = json.loads(GOLDEN.read_text())
    return doc


def test_the_golden_file_is_complete() -> None:
    doc = _golden()
    assert doc["format"] == "swanomaly-train-golden-v1"
    # The mainnet-only line trains five tables (commit d00c7a8); the testnet line had eight.
    assert len(doc["tables"]) == 5
    for t in doc["tables"]:
        assert len(t["examples"]) >= 200
        assert [len(layout["steps"]) for layout in t["layouts"]] == [8, 8]


def test_the_python_port_reproduces_every_golden_vector() -> None:
    doc = _golden()
    k, hh = doc["k"], doc["h"]
    for t in doc["tables"]:
        table, dim = t["table_id"], t["dim"]
        examples = [(e["f"], bool(e["y"])) for e in t["examples"]]
        seed = h.tagged_hash("swanomaly/v1/train-init", table.to_bytes(4, "little"))
        for layout, key in zip(t["layouts"], ("gl", "gn"), strict=True):
            hidden = layout["hidden"]
            w = m.init_weights(dim, hidden, seed)
            assert m.model_hash(dim, hidden, w).hex() == layout["initial_hash"], f"table {table}: initial model"
            # The gradient of every example against the initial model.
            for i, e in enumerate(t["examples"]):
                g = [0] * m.params(dim, hidden)
                m.add_gradient(dim, hidden, w, e["f"], bool(e["y"]), g)
                assert m.vector_hash(g).hex() == e[key], f"table {table} {key} example {i}"
            # Eight consecutive steps: held-out sums of the model before the step, then the new weights.
            for step in range(8):
                held = [(x["f"], bool(x["y"])) for x in t["heldout"][hh * step : hh * (step + 1)] if x is not None]
                score, base, n = m.heldout_sums(dim, hidden, w, held, doc["baseline_q16"])
                rec = layout["steps"][step]
                assert (str(score), str(base), n) == (rec["score_num"], rec["baseline_num"], rec["n"])
                w = m.train_step(dim, hidden, w, examples[k * step : k * (step + 1)], doc["lr_q16"], doc["clip"])
                assert m.model_hash(dim, hidden, w).hex() == rec["weights_hash"], f"table {table} step {step}"
            assert w == layout["final_weights"]


def test_the_integer_helpers_match_the_rust_definitions() -> None:
    assert [m.div_trunc(a, b) for a, b in ((7, 2), (-7, 2), (7, -2), (-7, -2))] == [3, -3, -3, 3]
    assert m.sigmoid_q16(0) == 32_768 and m.sigmoid_q16(-(10**9)) == 22 and m.sigmoid_q16(10**9) == 65_513
    assert m.clip_l2([3, 4], 10) == [3, 4] and m.clip_l2([300, 400], 100) == [60, 80]
    assert m.clip_l2([-300, 400], 100) == [-60, 80]  # truncation toward zero
    assert p.TRAIN_WINDOW_BLOCKS == p.HELDOUT_LAG_BLOCKS == 720


def test_the_dataset_record_has_the_borsh_layout_of_the_adr() -> None:
    # ADR 0149 part C: kind 16, id = table id u32 little endian, value = the 32-byte hash and nothing else.
    assert s.KIND_DATASET == 16
    assert s.DATASET_RECORD.to_bytes({"hash": bytes([0xAB]) * 32}) == bytes([0xAB]) * 32


def test_a_training_step_carries_the_bound_dataset_hash() -> None:
    st = _state(start=0, tables=(1003,))
    pinned = bytes([0xCD]) * 32
    st.put(s.KIND_DATASET, (1003).to_bytes(4, "little"), s.DATASET_RECORD, {"hash": pinned})
    seen: list[bytes | None] = []

    def spy(r: tr.TrainRequest) -> tr.Trained:
        seen.append(r.data_hash)
        return tr.stand_in(r)

    train_block(st, _chain(5), 1003, spy)
    assert seen == [pinned]
    # no record: nothing is bound
    st2 = _state(start=0, tables=(1003,))
    seen.clear()
    train_block(st2, _chain(5), 1003, spy)
    assert seen == [None]
