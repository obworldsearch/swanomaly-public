"""The training step of a block (ADR 0142).

For a block on a table that has a model, past ``training_start_height``, a node derives the training seeds from the
parent block and the held-out seeds from the block 720 earlier, asks the *trainer* for the new weights and the held-out
sums, and stores them in state. The trainer is the integer model of ``crates/swanomaly-mined-train`` (Q16 weights,
``i64`` accumulators, the simulators of the eight AI tables). This Python specification does not re-implement the eight
simulators: like the replay of an attempt (``replay.py``), the trainer is an *oracle* with a stated contract, and
everything around it is specified and differential-tested: which seeds it is given (and their byte encoding), which
weights and parameters, what is stored, the version counter, the held-out window and when it closes, the state keys and
the state root.

Contract of the oracle: ``trainer(request) -> Trained`` is a pure function of the request. ``new_weights`` has the
length of the request's weights; ``heldout.n`` is at most the number of held-out seeds; the held-out sums are the exact
squared errors (Q32) of the model *before* the step. A trainer that cannot answer raises :class:`TrainError`; the block
is then invalid.

:func:`stand_in` is the oracle of the differential corpus: the same function as ``StandInTrainer`` in
``crates/swanomaly-state/src/train.rs`` (a hash of every input), never a consensus path of a node. The corpus also
records, for every block that trained, the request the node built and the answer it got (``"train"`` in each step): the
differential test checks the request this specification builds against the node's, byte for byte.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass

from . import hashing as h

TRAIN_SEED = "swanomaly/v1/train"
HELDOUT_SEED = "swanomaly/v1/heldout"
STAND_IN = "swanomaly/v1/train-stand-in"
STAND_IN_WEIGHTS = "swanomaly/v1/train-stand-in/weights"
I32_MIN, I32_MAX = -(2**31), 2**31 - 1


def train_seed(parent_hash: bytes, height: int, table_id: int, index: int) -> bytes:
    """``H("swanomaly/v1/train", parent_hash[32] || height u64 LE || table_id u32 LE || index u32 LE)``."""
    return h.tagged_hash(
        TRAIN_SEED,
        parent_hash,
        height.to_bytes(8, "little"),
        table_id.to_bytes(4, "little"),
        index.to_bytes(4, "little"),
    )


def heldout_seed(anchor: bytes, height: int, table_id: int, index: int) -> bytes:
    """The held-out seed: ``H("swanomaly/v1/heldout", anchor[32] || height u64 LE || table_id u32 LE || index u32 LE)``.

    The anchor is the hash of the block 720 below the one being trained; the rest is as in :func:`train_seed`.
    """
    return h.tagged_hash(
        HELDOUT_SEED, anchor, height.to_bytes(8, "little"), table_id.to_bytes(4, "little"), index.to_bytes(4, "little")
    )


@dataclass(frozen=True)
class TrainRequest:
    table_id: int
    task_version: int
    dim: int
    hidden: int
    weights: tuple[int, ...]
    params: dict[str, int]  # k, h, lr_q16, clip, baseline_q16
    train_seeds: tuple[bytes, ...]
    heldout_seeds: tuple[bytes, ...]
    data_hash: bytes | None = None  # ADR 0149 part C: the dataset hash the genesis bound to the model, if any


@dataclass(frozen=True)
class Trained:
    weights: tuple[int, ...]
    score_num: int
    baseline_num: int
    n: int


class TrainError(Exception):
    """The trainer could not compute the step (no task for the table, or the task failed)."""


Trainer = Callable[[TrainRequest], Trained]


def stand_in(r: TrainRequest) -> Trained:
    weights = b"".join(w.to_bytes(4, "little", signed=True) for w in r.weights)
    seeds = b"".join(r.train_seeds) + b"".join(r.heldout_seeds)
    d = h.tagged_hash(
        STAND_IN,
        r.table_id.to_bytes(4, "little"),
        r.task_version.to_bytes(4, "little"),
        r.dim.to_bytes(2, "little"),
        r.hidden.to_bytes(2, "little"),
        r.params["lr_q16"].to_bytes(8, "little", signed=True),
        r.params["clip"].to_bytes(8, "little", signed=True),
        r.params["baseline_q16"].to_bytes(8, "little", signed=True),
        weights,
        len(r.train_seeds).to_bytes(4, "little"),
        len(r.heldout_seeds).to_bytes(4, "little"),
        seeds,
    )
    noise = h.tagged_xof(STAND_IN_WEIGHTS, d, length=len(r.weights)) if r.weights else b""
    new = tuple(min(I32_MAX, max(I32_MIN, w + b - 128)) for w, b in zip(r.weights, noise, strict=True))
    n = len(r.heldout_seeds)
    if n == 0:
        return Trained(new, 0, 0, 0)
    return Trained(new, int.from_bytes(d[0:8], "little"), int.from_bytes(d[8:16], "little"), n)
