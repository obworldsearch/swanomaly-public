"""What the Table Council signs, driven through the specification (ADR 0174).

Each rule has its tests, and the invariant it keeps, in its own file; the node tests the same rules
(`crates/swanomaly-state/src/council_tests`)."""

import random
from collections.abc import Callable
from typing import Any

from swanomaly_spec import params as p
from swanomaly_spec.execution import TxError, _plan, apply_scheduled_registry
from swanomaly_spec.state import State

IDS = [1003, 1004, 1011, 1012, 1013]
DELAY = p.REGISTRY_ACTIVATION_DELAY


def entry(table_id: int, base_weight: int) -> dict[str, Any]:
    return {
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


class Chain:
    """Transactions of block `height`, then at the end of a block the changes scheduled for the next one."""

    def __init__(self, weights: list[int], invariant: Callable[["Chain"], None]) -> None:
        self.st = State()
        self.weights = dict(zip(IDS, weights, strict=False))
        self.ids = list(self.weights)
        for table_id, weight in self.weights.items():
            table = {
                "entry": entry(table_id, weight),
                "status": p.TABLE_ACTIVE,
                "c_t": 0,
                "u_t": 0,
                "sponsored_weight": 0,
            }
            self.st.set_table(table)
        self.height = 1
        self.pending: set[int] = set()
        self.invariant = invariant

    def send(self, action: tuple[str, Any], due: int | None = None) -> None:
        for effect in _plan(self.st, self.height, bytes(32), "RegistryUpdate", {"action": action}):
            effect(self.st)
        if due is not None:
            self.pending.add(due)

    def advance(self, to: int) -> None:
        while self.pending and min(self.pending) <= to:
            at = min(self.pending)
            self.pending.remove(at)
            for _, change in self.st.schedule(at):
                apply_scheduled_registry(self.st, change)
            self.invariant(self)
        self.height = max(self.height, to)

    def drawable(self) -> list[int]:
        return [table_id for table_id, weight in self.st.draw_candidates() if weight > 0]


def deprecate(table_id: int, emergency: bool) -> tuple[str, Any]:
    return ("Deprecate", {"table_id": table_id, "emergency": emergency})


def reweight(table_id: int, weight: int, at: int) -> tuple[str, Any]:
    return ("Reweight", {"table_id": table_id, "base_weight": weight, "activation_height": at})


def run_random(seed: int, invariant: Callable[[Chain], None]) -> None:
    """A random sequence of what the Council can sign, then everything pending falls due."""
    rng = random.Random(seed)
    weights = [rng.choice([0, 1, 60, 100]) for _ in range(rng.randint(1, len(IDS)))]
    weights[rng.randrange(len(weights))] = 100
    chain = Chain(weights, invariant)
    for _ in range(rng.randint(1, 40)):
        chain.advance(chain.height + rng.choice([0, 0, 0, 0, 1, 2, DELAY - 1, DELAY, DELAY + 1]))
        table_id = rng.choice(chain.ids)
        delayed = chain.height + DELAY
        kind = rng.choice(["now", "now", "later", "later", "weight", "retire", "add", "upgrade"])
        try:
            if kind == "now":
                chain.send(deprecate(table_id, True))
            elif kind == "later":
                chain.send(deprecate(table_id, False), delayed)
            elif kind == "weight":
                at = delayed + rng.randrange(3)
                chain.send(reweight(table_id, rng.choice([0, 1, 500, 2**32 - 1]), at), at)
            elif kind == "retire":
                chain.send(("Retire", {"table_id": table_id}))
            elif kind == "add":
                chain.send(("Add", dict(entry(1099, 100), activation_height=delayed)), delayed)
            else:
                current = chain.st.table(table_id)
                assert current is not None
                version = dict(current["entry"], version=2, activation_height=delayed)
                chain.send(("Upgrade", version), delayed)
        except TxError:
            pass
        chain.invariant(chain)
    chain.advance(10**12)
    chain.invariant(chain)
