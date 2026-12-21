"""The real-data training task (ADR 0146, ``TASK_VERSION_REAL`` = 2), ported from ``real.rs``.

A second, independent implementation for the differential test of the real-data step. It parses the ``RDS1`` dataset
files, pins them by hash, draws a record from a seed and runs one step (held-out sums of the model before the step on
the held-out seeds, then the training step on the training seeds) with the integer model of :mod:`train_model`. It reads
the same files as the Rust and must give the same bits; it is never a consensus path of a node.

Layout of a file (little endian): ``"RDS1"``, table id ``u32``, features ``u16``, padding ``u16`` (zero), training
records ``u32``, held-out records ``u32``; then the training records and the held-out records, each ``dim`` x ``i32``
(Q16) and one label byte (0 or 1). The record of a seed is ``index = first 8 bytes of the seed (little endian) % n``
in the part the seed is for. Integer arithmetic only.
"""

from __future__ import annotations

import struct
from dataclasses import dataclass

from . import hashing as h
from . import train_model as m

MAGIC = b"RDS1"
HASH_TAG = "swanomaly/v1/real-data"
HEADER = 20
INIT_SEED_TAG = "swanomaly/v1/train-init"

# Table id -> (features, hash of the file: tagged BLAKE3 under HASH_TAG). Computed from the files by this port (not
# copied from the Rust), then compared with the arrays of ``real::PINNED`` in the Rust source by the test.
PINNED: dict[int, tuple[int, str]] = {
    1_003: (7, "f4653d47083f8b5c8f560cd77e6618fb7ac141f9fe850407850eddfaa0bd1a6d"),
    1_004: (5, "0dfea6f9e4f04b52dde9c3ef384534afc660afa1ce03352bdc41f9572dbed09e"),
    4_001: (8, "1ccf9e4f289521b8122e917c90dc2dbd90dc3a261021f426d72600406a340047"),
    8_002: (3, "7dc64496f714917d806ae38bd657defd213f852c1804b16763a0a06036b02b53"),
    8_006: (10, "3abacf1a5a4b646f9af403895842be4c1cd3152651f97c2702cd62545b01284b"),
    9_001: (5, "d4342807e5266e894ae59e00657e212a9bfc762188a09abd292be4464e337fcb"),
    9_004: (10, "64eec70536429fc176e874ff2f6db24519207824c87156caf367274341ab9c82"),
    15_001: (6, "44c905d3667df35a7b798fbbcffc171d8f3361c8fa1534e28c39c892087dc4ed"),
    23_012: (8, "81d9d9c72a63af61a451df2f699baccc639020b6c8f4ad3dcb68068a0195a85d"),
}


class RealDataError(Exception):
    """The file was refused: ``malformed``, ``empty``, ``wrong_table``, ``wrong_hash`` or ``no_task``."""


@dataclass(frozen=True)
class Dataset:
    table_id: int
    dim: int
    n_train: int
    n_held: int
    features: tuple[tuple[int, ...], ...]
    labels: tuple[bool, ...]
    hash: bytes

    def train_example(self, seed: bytes) -> tuple[list[int], bool]:
        """The training record of ``seed`` (drawn from the training part only)."""
        i = pick(seed, self.n_train)
        return list(self.features[i]), self.labels[i]

    def held_example(self, seed: bytes) -> tuple[list[int], bool]:
        """The held-out record of ``seed`` (drawn from the held-out part only)."""
        i = self.n_train + pick(seed, self.n_held)
        return list(self.features[i]), self.labels[i]

    def train_rate_q16(self) -> int:
        """The share of positive labels in the training part, as a Q16 probability."""
        return sum(self.labels[: self.n_train]) * 65_536 // self.n_train


def pick(seed: bytes, n: int) -> int:
    return int.from_bytes(seed[:8], "little") % n


def parse(data: bytes) -> Dataset:
    """Parses a file of format RDS1 (the hash is computed, not checked against a pin: see :func:`check_pin`)."""
    if len(data) < HEADER or data[:4] != MAGIC:
        raise RealDataError("malformed")
    table_id, dim, pad, n_train, n_held = struct.unpack_from("<IHHII", data, 4)
    if dim == 0 or pad != 0:
        raise RealDataError("malformed")
    if n_train == 0 or n_held == 0:
        raise RealDataError("empty")
    record = dim * 4 + 1
    if len(data) != HEADER + (n_train + n_held) * record:
        raise RealDataError("malformed")
    fmt = "<" + "i" * dim + "B"
    body = memoryview(data)[HEADER:]
    features: list[tuple[int, ...]] = []
    labels: list[bool] = []
    for offset in range(0, len(body), record):
        row = struct.unpack_from(fmt, body, offset)
        if row[dim] not in (0, 1):
            raise RealDataError("malformed")
        features.append(row[:dim])
        labels.append(row[dim] == 1)
    return Dataset(table_id, dim, n_train, n_held, tuple(features), tuple(labels), h.tagged_hash(HASH_TAG, data))


def check_pin(ds: Dataset) -> None:
    """Refuses a file that is not the pinned file of its table."""
    pin = PINNED.get(ds.table_id)
    if pin is None:
        raise RealDataError("no_task")
    if ds.dim != pin[0]:
        raise RealDataError("wrong_table")
    if ds.hash.hex() != pin[1]:
        raise RealDataError("wrong_hash")


def init_seed(table_id: int) -> bytes:
    """``chain::init_seed``: the fixed seed hash of the initial weights of a table."""
    return h.tagged_hash(INIT_SEED_TAG, table_id.to_bytes(4, "little"))


def step(
    ds: Dataset,
    dim: int,
    hidden: int,
    weights: list[int],
    train_seeds: list[bytes],
    held_seeds: list[bytes],
    lr: int,
    clip: int,
    baseline_q16: int,
) -> tuple[list[int], tuple[int, int, int]]:
    """``real::step_with``: the weights after the gradient of the training seeds, and the held-out sums (model,
    baseline, count) of the model *before* the step on the held-out seeds."""
    if dim != ds.dim:
        raise RealDataError("wrong_table")
    scored = m.heldout_sums(dim, hidden, weights, [ds.held_example(s) for s in held_seeds], baseline_q16)
    nxt = m.train_step(dim, hidden, weights, [ds.train_example(s) for s in train_seeds], lr, clip)
    return nxt, scored
