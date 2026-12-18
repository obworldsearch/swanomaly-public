"""Replay of an attempt (ADR 0139, ``docs/spec/PUBLIC-REPLAY.md`` section 3).

Every node runs the reference simulator of the drawn table on ``seed = attempt_seed(template_hash, nonce)``
and learns three facts: the trace digest D, whether the score reaches the block threshold
(S >= Cal(b)), and whether it reaches the share threshold (S >= Cal(b - 4 bits)). The 12 simulators are
bit-exact fixed-point code that this Python specification does not re-implement: like the BLS and ML-DSA
checks of earlier designs, the replay is an *oracle* with a stated contract, and everything around it
(when it is called, what is compared with its answer, which error each disagreement gives) is specified
and differential-tested.

:func:`stand_in` is the oracle of the differential corpus. It is the same function as ``StandIn`` in
``crates/swanomaly-node/src/bin/spec-vectors.rs`` (kept out of every consensus code path of the node):
the trace digest is ``H("swanomaly/v1/trace", seed)``, the block threshold is met when ``seed[0] >= 16``
and the share threshold when ``seed[0] >= 8`` (so a block score implies a share score, as with the real
curves). The corpus names the stand-in it was built with, and the differential test refuses any other.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass

from . import hashing as h

STAND_IN_BLOCK_MIN_BYTE = 16
STAND_IN_SHARE_MIN_BYTE = 8


@dataclass(frozen=True)
class Replayed:
    """What replaying one attempt produced."""

    trace_digest: bytes
    wins_block: bool
    wins_share: bool


class ReplayError(Exception):
    """The attempt could not be replayed (no engine for the table version, or the engine failed)."""


# (table_id, table_version, seed, rarity_bits) -> Replayed, or raises ReplayError.
Replay = Callable[[int, int, bytes, int], Replayed]


def stand_in(table_id: int, table_version: int, seed: bytes, rarity_bits: int) -> Replayed:
    return Replayed(
        trace_digest=h.tagged_hash(h.TRACE, seed),
        wins_block=seed[0] >= STAND_IN_BLOCK_MIN_BYTE,
        wins_share=seed[0] >= STAND_IN_SHARE_MIN_BYTE,
    )
