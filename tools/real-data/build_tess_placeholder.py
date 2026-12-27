#!/usr/bin/env python3
"""PLACEHOLDER data for the training-only table SPA-10 (ADR 0172 draft): SYNTHETIC, not astronomy, never for a genesis.

It writes an RDS1 file of 64 features for table 8010 so that the mechanism (register, train, hold out, sync) can be executed before the
light-curve file of the pre-registered TESS protocol exists. The label is a fixed noisy linear rule of the first eight features, so a
model that trains has something to learn; a score on it says nothing about any star.

Deterministic on every host: the only randomness is SHA-256 of a counter.

    python3 tools/real-data/build_tess_placeholder.py <output file>
"""

import hashlib
import struct
import sys

TABLE_ID = 8010
DIM = 64
TRAIN = 800
HELD = 300
ONE = 1 << 16


def stream():
    """Uniform integers in [0, 2^32) from SHA-256 of a counter."""
    counter = 0
    while True:
        block = hashlib.sha256(b"swanomaly/placeholder-tess/v1" + counter.to_bytes(8, "little")).digest()
        counter += 1
        yield from struct.unpack("<8I", block)


def normal(words):
    """Approximately a standard normal in Q16: the sum of twelve uniforms in [0, 1) minus six."""
    return sum(next(words) >> 16 for _ in range(12)) - 6 * ONE


def build() -> bytes:
    words = stream()
    out = bytearray(b"RDS1")
    out += struct.pack("<IHHII", TABLE_ID, DIM, 0, TRAIN, HELD)
    for _ in range(TRAIN + HELD):
        x = [max(-8 * ONE, min(8 * ONE, normal(words))) for _ in range(DIM)]
        score = x[0] + x[1] + x[2] + x[3] - x[4] - x[5] - x[6] - x[7] + 2 * normal(words)
        out += struct.pack(f"<{DIM}i", *x) + bytes([1 if score > 0 else 0])
    return bytes(out)


if __name__ == "__main__":
    data = build()
    with open(sys.argv[1], "wb") as f:
        f.write(data)
    print(f"{sys.argv[1]}: {len(data)} bytes, sha256 {hashlib.sha256(data).hexdigest()} (SYNTHETIC PLACEHOLDER)")
