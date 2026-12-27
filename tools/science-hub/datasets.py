"""The tasks of the science hub and their data, prepared once into one integer format (`SREC`).

    python -I tools/science-hub/datasets.py <dir of the .rds files> <work dir> [--swx <SWX-01 dir>]

Sources, all already on disk, nothing is downloaded:

- the data files of the launch models (`<table>.rds`), each checked against its pin in `real.rs`;
- the storm task (41 inputs from NASA OMNI2 and the GFZ Kp index, `tools/train-hub/swx_seq.py`), split by years.

Each task has three parts: training records; **selection** records, the only ones the hub uses to accept a model; **test**
records, never used by any decision. For the `.rds` tasks the held-out part of the file is cut in two contiguous halves (first
selection, second test): an alternating cut would put neighbouring hours of a time series on both sides.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import struct
import sys
import types
from array import array
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(1, str(HERE.parent / "train-hub"))
sys.path.insert(2, str(HERE.parents[1] / "spec-exec"))
try:
    import blake3  # noqa: F401
except ImportError:
    import blake3_pure

    sys.modules["blake3"] = types.SimpleNamespace(blake3=blake3_pure.blake3)  # type: ignore[assignment]

from swanomaly_spec import hashing as h  # noqa: E402
from swanomaly_spec import train_model as m  # noqa: E402
from swanomaly_spec import train_real as real  # noqa: E402

MAGIC = b"SREC"
HEAD = struct.Struct("<4sIQQ")
SELECTION_MAX = 2_000
TEST_MAX = 4_000
TABLES = (1_003, 1_004, 8_006, 8_010, 9_001, 9_004, 15_001, 23_012)
TESS_PIN = "0e5f9677260c83d04613406ccbea103ecb0cf7172424d76c1883dd494f8fb0c7"  # `real::TESS_HASH`
STORM_COLUMNS = list(range(5, 46))  # variant V2 of swx_seq: solar-wind history over 48 h and past Kp


def _clamp(v: int) -> int:
    return m.INPUT_LIMIT if v > m.INPUT_LIMIT else -m.INPUT_LIMIT if v < -m.INPUT_LIMIT else v


def pack(dim: int, train: list, score: list) -> bytes:
    body = array("i")
    for x, label in train + score:
        body.extend(x)
        body.append(label)
    assert body.itemsize == 4 and sys.byteorder == "little"
    return HEAD.pack(MAGIC, dim, len(train), len(score)) + body.tobytes()


class Records:
    """An `SREC` file: `train` then `score` records, each `dim` inputs and the label."""

    def __init__(self, raw: bytes) -> None:
        magic, self.dim, self.n_train, self.n_score = HEAD.unpack_from(raw)
        if magic != MAGIC or not 1 <= self.dim <= 64 or not self.n_train:
            raise ValueError("not a records file")
        if len(raw) != HEAD.size + (self.n_train + self.n_score) * (self.dim + 1) * 4:
            raise ValueError("wrong length")
        self.raw = raw
        self.sha256 = hashlib.sha256(raw).hexdigest()
        self.values = array("i")
        self.values.frombytes(raw[HEAD.size :])

    def example(self, index: int) -> tuple[list[int], int]:
        """Record `index` (training records first) and its target in Q16."""
        stride = self.dim + 1
        row = self.values[index * stride : (index + 1) * stride]
        return row[: self.dim].tolist(), row[self.dim] << m.FRAC

    def score_set(self) -> list[tuple[list[int], int]]:
        return [self.example(i) for i in range(self.n_train, self.n_train + self.n_score)]

    def rate(self) -> int:
        stride = self.dim + 1
        return sum(self.values[self.dim : self.n_train * stride : stride]) * 65_536 // self.n_train

    def baseline(self) -> int:
        """Squared error of the constant equal to the training rate of positives, on the scoring records."""
        rate, stride = self.rate(), self.dim + 1
        labels = self.values[self.n_train * stride + self.dim :: stride]
        return sum((rate - (v << m.FRAC)) ** 2 for v in labels)


def _thin(records: list, most: int) -> list:
    return records[:: max(1, -(-len(records) // most))]


def from_rds(path: Path, table_id: int) -> tuple[int, list, list, list, str]:
    raw = path.read_bytes()
    magic, got, dim, pad, n_train, n_held = struct.unpack_from("<4sIHHII", raw)
    record = dim * 4 + 1
    if magic != real.MAGIC or got != table_id or pad or len(raw) != 20 + (n_train + n_held) * record:
        raise ValueError(f"{path}: not the RDS1 file of table {table_id}")
    pin = TESS_PIN if table_id == 8_010 else real.PINNED[table_id][1]
    if h.tagged_hash(real.HASH_TAG, raw).hex() != pin:
        raise ValueError(f"{path}: not the pinned file of table {table_id}")
    unpack = struct.Struct("<" + "i" * dim + "B").unpack_from

    def read(i: int) -> tuple[list[int], int]:
        row = unpack(raw, 20 + i * record)
        return [_clamp(v) for v in row[:-1]], row[-1]

    held = range(n_train, n_train + n_held)
    half = n_held // 2
    return (dim, [read(i) for i in range(n_train)], _thin([read(i) for i in held[:half]], SELECTION_MAX),
            _thin([read(i) for i in held[half:]], TEST_MAX), pin)


def from_storm(swx_dir: Path, work: Path) -> tuple[int, list, list, list, str]:
    import swx_seq

    cache = work / "swx.bin"
    if not cache.exists():
        swx_seq.build(swx_dir, cache)
    data = swx_seq.Set(cache)
    parts = []
    for split in range(3):
        rows = []
        for i in data.span(split):
            x, t, _year = data.record(i, STORM_COLUMNS)
            rows.append(([_clamp(v) for v in x], t >> m.FRAC))
        parts.append(rows)
    pin = hashlib.sha256(cache.read_bytes()).hexdigest()
    return len(STORM_COLUMNS), parts[0], _thin(parts[1], SELECTION_MAX), _thin(parts[2], TEST_MAX), pin


def prepare(rds_dir: Path, work: Path, swx_dir: Path | None) -> dict:
    work.mkdir(parents=True, exist_ok=True)
    manifest: dict = {}
    sources = [(str(t), lambda t=t: from_rds(rds_dir / f"{t}.rds", t)) for t in TABLES]
    if swx_dir:
        sources.append(("storm", lambda: from_storm(swx_dir, work)))
    for name, read in sources:
        dim, train, selection, test, source = read()
        entry = {"dim": dim, "source_pin": source, "train": len(train), "selection": len(selection), "test": len(test)}
        for part, score in (("selection", selection), ("test", test)):
            raw = pack(dim, train, score)
            (work / f"{name}.{part}.srec").write_bytes(raw)
            entry[f"{part}_sha256"] = hashlib.sha256(raw).hexdigest()
        manifest[name] = entry
        print(f"{name}: {dim} inputs, {len(train)} training, {len(selection)} selection, {len(test)} test records")
    (work / "manifest.json").write_text(json.dumps(manifest, indent=1, sort_keys=True))
    return manifest


def load(work: Path, name: str, part: str = "selection") -> Records:
    """The prepared records of a task, checked against the manifest."""
    manifest = json.loads((work / "manifest.json").read_text())
    records = Records((work / f"{name}.{part}.srec").read_bytes())
    if records.sha256 != manifest[name][f"{part}_sha256"]:
        raise ValueError(f"{name}: the {part} file is not the one of the manifest")
    return records


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("rds", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--swx", type=Path)
    args = parser.parse_args()
    prepare(args.rds, args.work, args.swx)


if __name__ == "__main__":
    main()
