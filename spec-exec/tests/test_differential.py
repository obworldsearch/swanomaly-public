"""Differential test against the node (§21.4): replay corpora written by `spec-vectors` and agree
with every verdict and every state root.

Corpora come from `just spec-diff`, which writes them to $SWANOMALY_SPEC_VECTORS.

The corpus is built with the stand-in engine and the stand-in trainer (ADR 0139, ADR 0142). For every block that
trained, the corpus also holds what the node asked its trainer and what it answered; the specification builds the same
request itself (seeds, weights, parameters) and must get the same answer from its own stand-in.
"""

import json
import os
from pathlib import Path
from typing import Any

import pytest

from swanomaly_spec import genesis
from swanomaly_spec import replay as r
from swanomaly_spec import train as tr
from swanomaly_spec.transition import BlockError, connect

VECTORS = Path(os.environ.get("SWANOMALY_SPEC_VECTORS", "/target/spec-vectors"))
FILES = sorted(VECTORS.glob("*.json")) if VECTORS.is_dir() else []


class Spy:
    """The stand-in trainer, noting every request it is given and every answer."""

    def __init__(self) -> None:
        self.calls: list[tuple[tr.TrainRequest, tr.Trained]] = []

    def __call__(self, request: tr.TrainRequest) -> tr.Trained:
        out = tr.stand_in(request)
        self.calls.append((request, out))
        return out


def _transcript(request: tr.TrainRequest, out: tr.Trained) -> dict[str, Any]:
    return {
        "table_id": request.table_id,
        "task_version": request.task_version,
        "dim": request.dim,
        "hidden": request.hidden,
        "params": request.params,
        "weights": list(request.weights),
        "train_seeds": [x.hex() for x in request.train_seeds],
        "heldout_seeds": [x.hex() for x in request.heldout_seeds],
        "new_weights": list(out.weights),
        "score_num": str(out.score_num),
        "baseline_num": str(out.baseline_num),
        "n": out.n,
        "data_hash": None if request.data_hash is None else request.data_hash.hex(),
    }


@pytest.mark.skipif(not FILES, reason=f"no corpus in {VECTORS}; run `just spec-diff`")
@pytest.mark.parametrize("path", FILES, ids=lambda p: p.stem)
def test_spec_agrees_with_the_node(path: Path) -> None:
    doc: dict[str, Any] = json.loads(path.read_text())
    # The corpus is built with the stand-in engine; the specification replays it with the same stand-in (ADR 0139).
    assert doc["replay"] == {
        "engine": "stand-in",
        "block_min_byte": r.STAND_IN_BLOCK_MIN_BYTE,
        "share_min_byte": r.STAND_IN_SHARE_MIN_BYTE,
    }
    assert doc["trainer"] == {"engine": "stand-in"}
    state, chain = genesis.build(doc["genesis"])
    assert chain.genesis_hash.hex() == doc["genesis_hash"], "genesis hash"
    # ADR 0158: a corpus may run with the release of the unlocked vesting founder coins active.
    chain.founder_release_from = doc.get("founder_release_from", 2**64 - 1)
    # ADR 0151, 0153, 0165: a corpus may run with the stall relief active and the mainnet half-life.
    chain.stall_relief_from = doc.get("stall_relief_from", 2**64 - 1)
    chain.stall_relief_scale = doc.get("stall_relief_scale", 1)
    chain.asert_half_life = doc.get("asert_half_life", 3_600)
    trained = 0
    for i, step in enumerate(doc["steps"]):
        where = f"step {i} ({step['label']}, height {chain.parent['height'] + 1})"
        spy = Spy()
        try:
            state = connect(state, chain, bytes.fromhex(step["block"]), step["node_clock"], r.stand_in, spy)
            verdict: dict[str, Any] = {"ok": True, "state_root": state.root().hex()}
        except BlockError as e:
            verdict = {"ok": False, "error": e.code}
        expected = {k: step[k] for k in ("ok", "state_root", "error") if k in step}
        assert verdict == expected, where
        if verdict["ok"]:
            # What the node asked its trainer is what the specification asks its own, and the answers agree.
            if step["train"] is None:
                assert spy.calls == [], where
            else:
                assert len(spy.calls) == 1, where
                assert _transcript(*spy.calls[0]) == step["train"], where
                trained += 1
    assert trained > 0 or len(doc["steps"]) < 40, "no block of the corpus trained a model"
