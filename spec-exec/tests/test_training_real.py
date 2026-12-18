"""The real-data training task (ADR 0146): an independent Python port checked against the Rust build.

- Always run: the file format, the refusal of a bad file, the draw of a record from a seed (the training seed reads
  the training part and the held-out seed the held-out part), one step on a small synthetic file.
- With the real files (``SWANOMALY_REAL_DATA_DIR=<dir>``, files ``<table id>.rds``): the pinned hash of each file,
  computed here, equals the one in ``real.rs``; and the draws and the 8 consecutive steps of every table recomputed
  here equal the committed golden vectors of the Rust (``golden/real-v1.txt`` for the logistic model,
  ``golden/real-v1-net8.txt`` for a network of 8 hidden units from the chain's initial weights). A difference in
  either file means two implementations of the consensus step disagree.
"""

import os
import re
import struct
from pathlib import Path

import pytest

from swanomaly_spec import hashing as h
from swanomaly_spec import train_model as m
from swanomaly_spec import train_real as r

CRATE = Path(__file__).resolve().parents[2] / "crates" / "swanomaly-mined-train"
LR, CLIP = 32_768, 262_144
U64 = (1 << 64) - 1


def _synthetic(n_train: int, n_held: int, table: int = 9_999) -> bytes:
    """The synthetic file of the Rust test: two features, label "first feature above zero"."""
    out = bytearray(b"RDS1" + struct.pack("<IHHII", table, 2, 0, n_train, n_held))
    x = 12_345
    for _ in range(n_train + n_held):
        x = (x * 6_364_136_223_846_793_005 + 1_442_695_040_888_963_407) & U64
        a = ((x >> 40) % 16_001 - 8_000) * 8
        x = (x * 6_364_136_223_846_793_005 + 1_442_695_040_888_963_407) & U64
        b = (x >> 40) % 16_001 - 8_000
        out += struct.pack("<iiB", a, b, 1 if a > 0 else 0)
    return bytes(out)


def _seeds(tag: int, n: int) -> list[bytes]:
    return [h.tagged_hash("test/real", bytes([tag, i % 256, i // 256])) for i in range(n)]


def test_a_bad_file_is_refused_like_the_rust_does() -> None:
    good = _synthetic(10, 5)
    assert r.parse(good).dim == 2
    with pytest.raises(r.RealDataError, match="malformed"):
        r.parse(b"X" + good[1:])
    with pytest.raises(r.RealDataError, match="malformed"):
        r.parse(good[:-1])
    with pytest.raises(r.RealDataError, match="malformed"):
        r.parse(good + b"\x00")
    with pytest.raises(r.RealDataError, match="malformed"):
        r.parse(good[:-1] + b"\x02")
    with pytest.raises(r.RealDataError, match="empty"):
        r.parse(_synthetic(10, 0))
    with pytest.raises(r.RealDataError, match="malformed"):
        r.parse(b"")


def test_the_hash_is_the_pinned_construction_and_an_unpinned_table_has_no_task() -> None:
    data = _synthetic(10, 5)
    ds = r.parse(data)
    assert ds.hash == h.tagged_hash("swanomaly/v1/real-data", data)
    with pytest.raises(r.RealDataError, match="no_task"):
        r.check_pin(ds)


def test_training_seeds_read_the_training_part_and_held_out_seeds_the_held_out_part() -> None:
    ds = r.parse(_synthetic(300, 100))
    assert (ds.n_train, ds.n_held, ds.dim) == (300, 100, 2)
    train_idx = set()
    for s in _seeds(1, 2_000):
        f, y = ds.train_example(s)
        train_idx.add(tuple(f))
        assert y == (f[0] > 0)
    held_set = {tuple(ds.held_example(s)[0]) for s in _seeds(2, 2_000)}
    assert 200 < len(train_idx) <= 300
    assert held_set.isdisjoint(train_idx)
    assert r.pick(bytes([5, 0, 0, 0, 0, 0, 0, 0]) + bytes(24), 3) == 2


def test_a_step_is_deterministic_and_learns_a_separable_task() -> None:
    ds = r.parse(_synthetic(400, 200))
    w = m.init_weights(2, 0, bytes(32))
    first = r.step(ds, 2, 0, w, _seeds(3, 32), _seeds(4, 8), LR, CLIP, 6_554)
    assert first == r.step(ds, 2, 0, w, _seeds(3, 32), _seeds(4, 8), LR, CLIP, 6_554)
    assert first[1][2] == 8
    score = base = 0
    for rnd in range(120):
        w, (s, b, _) = r.step(ds, 2, 0, w, _seeds(10 + rnd, 32), _seeds(200, 8), LR, CLIP, 6_554)
        if rnd >= 100:
            score, base = score + s, base + b
    assert score < base
    assert m.predict(2, 0, w, [40_000, 0]) > m.predict(2, 0, w, [-40_000, 0])
    with pytest.raises(r.RealDataError, match="wrong_table"):
        r.step(ds, 3, 0, [0, 0, 0, 0], _seeds(1, 2), _seeds(2, 2), 1, 1, 6_554)


# ---- the real files and the committed golden vectors of the Rust build ------------------------------------------


def _real_dir() -> Path:
    d = os.environ.get("SWANOMALY_REAL_DATA_DIR")
    if not d or not Path(d).is_dir():
        pytest.skip("needs the real files: SWANOMALY_REAL_DATA_DIR=<dir with <table id>.rds>")
    return Path(d)


def _rust_pins() -> dict[int, str]:
    """The pinned hashes as written in ``real.rs`` (table id -> hex)."""
    src = (CRATE / "src" / "real.rs").read_text()
    block = src[src.index("pub const PINNED") : src.index("pub fn real_dim")]
    out: dict[int, str] = {}
    for entry in re.finditer(r"table_id:\s*([\d_]+),.*?hash:\s*\[(.*?)\]", block, re.S):
        out[int(entry.group(1).replace("_", ""))] = "".join(b[2:] for b in re.findall(r"0x[0-9a-f]{2}", entry.group(2)))
    return out


def _load(directory: Path) -> dict[int, r.Dataset]:
    return {t: r.parse((directory / f"{t}.rds").read_bytes()) for t in sorted(r.PINNED)}


def test_the_pinned_hashes_computed_here_equal_the_ones_in_the_rust() -> None:
    files = _load(_real_dir())
    pins = _rust_pins()
    assert set(pins) == set(r.PINNED) == set(files)
    for table, ds in files.items():
        r.check_pin(ds)
        assert ds.hash.hex() == pins[table], table
        assert r.PINNED[table] == (ds.dim, pins[table])


def _golden_line(table: int, ds: r.Dataset, hidden: int) -> str:
    """``golden_lines`` of ``real_tests.rs`` for one table."""
    acc = b""
    for i in range(256):
        seed = h.tagged_hash("golden/real/example", table.to_bytes(4, "little") + i.to_bytes(4, "little"))
        for feats, y in (ds.train_example(seed), ds.held_example(seed)):
            acc += b"".join(v.to_bytes(4, "little", signed=True) for v in feats) + bytes([1 if y else 0])
    examples = h.tagged_hash("golden/real/examples", acc)
    w = m.init_weights(ds.dim, 0, bytes(32)) if hidden == 0 else m.init_weights(ds.dim, hidden, r.init_seed(table))
    steps = b""
    for rnd in range(8):

        def make(tag: str, n: int, rnd: int = rnd) -> list[bytes]:
            return [
                h.tagged_hash(tag, table.to_bytes(4, "little") + rnd.to_bytes(4, "little") + i.to_bytes(4, "little"))
                for i in range(n)
            ]

        w, (score, _, _) = r.step(
            ds,
            ds.dim,
            hidden,
            w,
            make("golden/real/train", 32),
            make("golden/real/held", 8),
            LR,
            CLIP,
            ds.train_rate_q16(),
        )
        steps += m.model_hash(ds.dim, hidden, w) + score.to_bytes(16, "little")
    return f"{table} {examples.hex()} {h.tagged_hash('golden/real/steps', steps).hex()}"


@pytest.mark.parametrize(("name", "hidden"), [("real-v1.txt", 0), ("real-v1-net8.txt", 8)])
def test_the_python_port_reproduces_the_golden_vectors_of_the_rust(name: str, hidden: int) -> None:
    files = _load(_real_dir())
    golden = (CRATE / "golden" / name).read_text().splitlines()
    by_table = {int(line.split()[0]): line for line in golden}
    assert set(by_table) == set(files)
    for table, ds in files.items():
        assert _golden_line(table, ds, hidden) == by_table[table], table
