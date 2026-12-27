"""Off-consensus training hub: miners explore candidate models, the hub verifies the result (first vertical slice).

Reuses the specification's integer network (`swanomaly_spec.train_model`, the mirror of `intnet.rs`) and data format (`RDS1`).
Nothing here touches consensus, rewards or a block. Rules and measurements: `docs/analysis/ai-hybrid-hub-protocol-2026-12-24.md`.

Why a unit is a population of candidates and not a gradient: every extra miner then explores something different, and checking the
result costs one candidate and one scoring whatever the number of candidates the miner computed. A candidate is a pure function of
public values, so nobody can inject weights of his own choosing into the champion.
"""

from __future__ import annotations

import struct
import sys
import types
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(1, str(HERE.parents[1] / "spec-exec"))
try:
    import blake3  # noqa: F401
except ImportError:
    import blake3_pure

    sys.modules["blake3"] = types.SimpleNamespace(blake3=blake3_pure.blake3)  # type: ignore[assignment]

from swanomaly_spec import hashing as h  # noqa: E402
from swanomaly_spec import train_model as m  # noqa: E402
from swanomaly_spec import train_real as real  # noqa: E402

# Fixed by the protocol.
CANDIDATES = 8
STEPS = 32
BATCH = 16
FRESH_HIDDEN = 8
SELECTION_MAX = 1_000
TEST_MAX = 4_000
AUDIT_ONE_IN = 8
STRIKES_TO_BAN = 2
MARGIN = 1_024  # the champion changes only for a gain above 1 part in this
SATURATED_AFTER = 3  # rounds without a gain

TASKS = (1_003, 1_004, 8_006, 8_010, 9_001, 9_004, 15_001, 23_012)
TESS_PIN = "0e5f9677260c83d04613406ccbea103ecb0cf7172424d76c1883dd494f8fb0c7"  # `real::TESS_HASH`

UNIT_TAG = "swanomaly/v1/hub/unit"
CANDIDATE_TAG = "swanomaly/v1/hub/candidate"
LEAF_TAG = "swanomaly/v1/hub/leaf"
CHALLENGE_TAG = "swanomaly/v1/hub/challenge"
VERSION_TAG = "swanomaly/v1/hub/version"

_M64 = (1 << 64) - 1


class Data:
    """A pinned data file, read record by record, with its selection and test sets."""

    def __init__(self, path: Path) -> None:
        raw = Path(path).read_bytes()
        magic, table_id, dim, pad, n_train, n_held = struct.unpack_from("<4sIHHII", raw)
        record = dim * 4 + 1
        if magic != real.MAGIC or pad or not n_train or not n_held or len(raw) != 20 + (n_train + n_held) * record:
            raise ValueError(f"{path}: not an RDS1 file")
        pin = TESS_PIN if table_id == 8_010 else real.PINNED[table_id][1]
        if h.tagged_hash(real.HASH_TAG, raw).hex() != pin:
            raise ValueError(f"{path}: not the pinned file of table {table_id}")
        self.pin = pin
        self.raw, self.table_id, self.dim, self.n_train, self.record = raw, table_id, dim, n_train, record
        self.unpack = struct.Struct("<" + "i" * dim + "B").unpack_from
        positives = sum(raw[20 + i * record + dim * 4] for i in range(n_train))
        self.rate = positives * 65_536 // n_train
        self.selection = self._set(range(n_train, n_train + n_held)[0::2], SELECTION_MAX)
        self.test = self._set(range(n_train, n_train + n_held)[1::2], TEST_MAX)

    def example(self, index: int) -> tuple[list[int], int]:
        """Record `index`, inputs clamped as the model clamps them, and its target in Q16."""
        row = self.unpack(self.raw, 20 + index * self.record)
        lim = m.INPUT_LIMIT
        return [lim if v > lim else -lim if v < -lim else v for v in row[:-1]], row[-1] << m.FRAC

    def _set(self, indices: range, most: int) -> list[tuple[list[int], int]]:
        stride = max(1, -(-len(indices) // most))
        return [self.example(i) for i in indices[::stride]]

    def baseline(self, records: list[tuple[list[int], int]]) -> int:
        return sum((self.rate - t) ** 2 for _, t in records)


def _compile(dim: int, hidden: int):
    """Unrolled scoring and gradient of one shape: the same integers as `train_model`, several times faster."""
    xs = ", ".join(f"x{c}" for c in range(dim))
    dot = lambda row: " + ".join(f"x{c}*w[{row + c}]" for c in range(dim))  # noqa: E731
    forward = []
    if hidden == 0:
        forward.append(f"logit = (({dot(0)}) >> 16) + w[{dim}]")
    else:
        b1, w2 = hidden * dim, hidden * dim + hidden
        for u in range(hidden):
            forward.append(f"z{u} = (({dot(u * dim)}) >> 16) + w[{b1 + u}]")
            forward.append(f"a{u} = 0 if z{u} < 0 else {m.ACT_LIMIT} if z{u} > {m.ACT_LIMIT} else z{u}")
        terms = " + ".join(f"a{u}*w[{w2 + u}]" for u in range(hidden))
        forward.append(f"logit = (({terms}) >> 16) + w[{w2 + hidden}]")
    forward += [
        f"logit = {-8 * m.ONE} if logit < {-8 * m.ONE} else {8 * m.ONE - 1} if logit > {8 * m.ONE - 1} else logit",
        f"s = logit + {8 * m.ONE}",
        "k = s >> 16",
        "err = K[k] + (((K[k + 1] - K[k]) * (s & 65535)) >> 16) - t",
    ]
    sse = ["def sse(w, records, K=K):", "    total = 0", f"    for ({xs},), t in records:"]
    sse += [f"        {line}" for line in forward] + ["        total += err * err", "    return total"]
    grad = ["def grad(w, records, acc, K=K):", f"    for ({xs},), t in records:"]
    grad += [f"        {line}" for line in forward]
    if hidden == 0:
        grad += [f"        acc[{c}] += (err * x{c}) >> 16" for c in range(dim)] + [f"        acc[{dim}] += err"]
    else:
        b1, w2 = hidden * dim, hidden * dim + hidden
        for u in range(hidden):
            grad.append(f"        d = (err * w[{w2 + u}]) >> 16 if 0 < z{u} < {m.ACT_LIMIT} else 0")
            grad.append("        if d:")
            grad += [f"            acc[{u * dim + c}] += (d * x{c}) >> 16" for c in range(dim)]
            grad.append(f"            acc[{b1 + u}] += d")
            grad.append(f"        acc[{w2 + u}] += (err * a{u}) >> 16")
        grad.append(f"        acc[{w2 + hidden}] += err")
    scope: dict = {"K": m.KNOTS}
    exec("\n".join(sse) + "\n" + "\n".join(grad), scope)  # noqa: S102 - source built above from two integers
    return scope["sse"], scope["grad"]


_KERNELS: dict[tuple[int, int], tuple] = {}


def kernels(dim: int, hidden: int):
    if (dim, hidden) not in _KERNELS:
        _KERNELS[(dim, hidden)] = _compile(dim, hidden)
    return _KERNELS[(dim, hidden)]


@dataclass(frozen=True)
class Model:
    hidden: int
    weights: tuple[int, ...]

    def hash(self, dim: int) -> bytes:
        return m.model_hash(dim, self.hidden, list(self.weights))


def score(data: Data, model: Model, records: list) -> int:
    """Squared error (Q32, exact) of `model` on `records`; lower is better."""
    return kernels(data.dim, model.hidden)[0](model.weights, records)


def skill(data: Data, model: Model, records: list) -> float:
    return 1.0 - score(data, model, records) / data.baseline(records)


def unit_seed(table_id: int, champion_hash: bytes, miner: bytes, unit_no: int) -> bytes:
    return h.tagged_hash(UNIT_TAG, table_id.to_bytes(4, "little"), champion_hash, miner, unit_no.to_bytes(8, "little"))


def candidate(data: Data, champion: Model, seed: bytes, j: int) -> Model:
    """Candidate `j` of a unit: hyperparameters, start and records all come from the hash of (unit seed, j)."""
    d = h.tagged_hash(CANDIDATE_TAG, seed, j.to_bytes(4, "little"))
    lr = 1 << (10 + d[0] % 7)
    clip = 1 << (14 + d[1] % 5)
    if d[2] % 4 == 0:
        hidden = FRESH_HIDDEN if d[3] % 4 == 0 else 0
        weights = m.init_weights(data.dim, hidden, d)
    else:
        hidden, weights = champion.hidden, list(champion.weights)
    grad = kernels(data.dim, hidden)[1]
    state = int.from_bytes(d[8:16], "little")
    n_params = m.params(data.dim, hidden)
    for _ in range(STEPS):
        batch = []
        for _ in range(BATCH):
            state = (state + 0x9E3779B97F4A7C15) & _M64  # splitmix64
            z = state
            z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & _M64
            z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & _M64
            batch.append(data.example((z ^ (z >> 31)) % data.n_train))
        total = [0] * n_params
        grad(weights, batch, total)
        mean = [m.div_trunc(v, BATCH) for v in total]
        weights = m.apply_update(weights, m.clip_l2(mean, clip), lr)
    return Model(hidden, tuple(weights))


def leaf(seed: bytes, j: int, model_hash: bytes, error: int) -> bytes:
    return h.tagged_hash(LEAF_TAG, seed, j.to_bytes(4, "little"), model_hash, error.to_bytes(16, "little"))


def merkle_proof(leaves: list[bytes], index: int) -> list[tuple[bool, bytes]]:
    """Siblings from the leaf to the root of `hashing.merkle_root` (an odd last node is promoted)."""
    level, proof = [h.merkle_leaf(x) for x in leaves], []
    while len(level) > 1:
        sibling = index ^ 1
        if sibling < len(level):
            proof.append((sibling < index, level[sibling]))
        nxt = [h.merkle_node(level[i], level[i + 1]) for i in range(0, len(level) - 1, 2)]
        if len(level) % 2:
            nxt.append(level[-1])
        level, index = nxt, index // 2
    return proof


def merkle_check(root: bytes, value: bytes, proof: list[tuple[bool, bytes]]) -> bool:
    node = h.merkle_leaf(value)
    for left, sibling in proof:
        node = h.merkle_node(sibling, node) if left else h.merkle_node(node, sibling)
    return node == root


@dataclass(frozen=True)
class Submission:
    table_id: int
    champion_hash: bytes
    miner: bytes
    unit_no: int
    root: bytes
    best: int
    model: Model
    error: int  # claimed squared error on the selection set

    def size(self) -> int:
        """Bytes on the wire: ids and hashes, then the weights."""
        return 4 + 32 + 32 + 8 + 32 + 4 + 4 + 16 + 4 * len(self.model.weights)


@dataclass
class Work:
    """What a miner keeps of a unit until the hub has answered."""

    submission: Submission
    hashes: list[bytes]
    errors: list[int]
    leaves: list[bytes]

    def open(self, j: int) -> tuple[bytes, int, list]:
        return self.hashes[j], self.errors[j], merkle_proof(self.leaves, j)


def mine(data: Data, champion: Model, miner: bytes, unit_no: int) -> Work:
    """The miner's work: every candidate of the unit, the commitment to all of them and the best one."""
    champion_hash = champion.hash(data.dim)
    seed = unit_seed(data.table_id, champion_hash, miner, unit_no)
    models = [candidate(data, champion, seed, j) for j in range(CANDIDATES)]
    errors = [score(data, x, data.selection) for x in models]
    hashes = [x.hash(data.dim) for x in models]
    leaves = [leaf(seed, j, hashes[j], errors[j]) for j in range(CANDIDATES)]
    best = min(range(CANDIDATES), key=lambda j: (errors[j], j))
    sub = Submission(data.table_id, champion_hash, miner, unit_no, h.merkle_root(leaves), best, models[best], errors[best])
    return Work(sub, hashes, errors, leaves)


@dataclass
class Task:
    data: Data
    champion: Model
    error: int
    head: bytes
    version: int = 0
    stale_rounds: int = 0
    best: Submission | None = None
    used: set = field(default_factory=set)


class Hub:
    """The verifier: what an ordinary CPU node or server runs. It never searches, it only checks."""

    def __init__(self) -> None:
        self.tasks: dict[int, Task] = {}
        self.strikes: dict[bytes, int] = {}
        self.recomputed = 0
        self.scored = 0

    def add(self, data: Data) -> None:
        champion = Model(0, tuple([0] * (data.dim + 1)))
        error = score(data, champion, data.selection)
        head = h.tagged_hash(VERSION_TAG, data.table_id.to_bytes(4, "little"), champion.hash(data.dim))
        self.tasks[data.table_id] = Task(data, champion, error, head)

    def banned(self, miner: bytes) -> bool:
        return self.strikes.get(miner, 0) >= STRIKES_TO_BAN

    def _strike(self, miner: bytes, why: str) -> str:
        self.strikes[miner] = self.strikes.get(miner, 0) + 1
        return why

    def assign(self, miner: bytes, beacon: bytes) -> int:
        """The task of a miner for a round: drawn from public values, four times more often where the model still improves."""
        weights = [(t, 1 if task.stale_rounds >= SATURATED_AFTER else 4) for t, task in sorted(self.tasks.items())]
        pick = int.from_bytes(h.tagged_hash(CHALLENGE_TAG, b"assign", beacon, miner)[:8], "little") % sum(w for _, w in weights)
        for table_id, weight in weights:
            if pick < weight:
                return table_id
            pick -= weight
        raise AssertionError("unreachable")

    def saturated(self) -> list[int]:
        """Tasks that need new data: no gain for `SATURATED_AFTER` rounds."""
        return [t for t, task in sorted(self.tasks.items()) if task.stale_rounds >= SATURATED_AFTER]

    def audit(self, beacon: bytes, sub: Submission) -> int | None:
        """The candidate to challenge, if this unit is one of those drawn. The miner cannot know `beacon` when he commits."""
        d = h.tagged_hash(CHALLENGE_TAG, beacon, sub.root, sub.miner, sub.unit_no.to_bytes(8, "little"))
        if d[0] % AUDIT_ONE_IN:
            return None
        j = int.from_bytes(d[1:9], "little") % (CANDIDATES - 1)
        return j + 1 if j >= sub.best else j

    def submit(self, sub: Submission, beacon: bytes, opening) -> str:
        """`opening(j)` returns the miner's (model hash, error, proof) for candidate `j`. Returns "ok" or why not."""
        task = self.tasks.get(sub.table_id)
        if task is None:
            return "unknown_task"
        if self.banned(sub.miner):
            return "banned"
        data = task.data
        if sub.champion_hash != task.champion.hash(data.dim):
            return "stale_champion"
        if (sub.miner, sub.unit_no) in task.used:
            return "unit_reused"
        hidden = sub.model.hidden
        if hidden not in (0, FRESH_HIDDEN, task.champion.hidden) or len(sub.model.weights) != m.params(data.dim, hidden):
            return "bad_shape"
        if not 0 <= sub.best < CANDIDATES or any(not m.I32_MIN <= w <= m.I32_MAX for w in sub.model.weights):
            return "bad_shape"
        task.used.add((sub.miner, sub.unit_no))
        self.scored += 1
        if score(data, sub.model, data.selection) != sub.error:
            return self._strike(sub.miner, "wrong_score")
        seed = unit_seed(sub.table_id, sub.champion_hash, sub.miner, sub.unit_no)
        contender = sub.error * MARGIN < task.error * (MARGIN - 1) and (task.best is None or sub.error < task.best.error)
        if contender:
            self.recomputed += 1
            if candidate(data, task.champion, seed, sub.best) != sub.model:
                return self._strike(sub.miner, "not_reproducible")
        j = self.audit(beacon, sub)
        if j is not None:
            model_hash, error, proof = opening(j)
            self.recomputed += 1
            mine_again = candidate(data, task.champion, seed, j)
            honest = mine_again.hash(data.dim) == model_hash and score(data, mine_again, data.selection) == error
            if not honest or not merkle_check(sub.root, leaf(seed, j, model_hash, error), proof):
                return self._strike(sub.miner, "audit_failed")
        if contender:
            task.best = sub
        return "ok"

    def close_round(self, table_id: int) -> bool:
        """Takes the best verified candidate of the round, if any, as the new champion."""
        task = self.tasks[table_id]
        best, task.best = task.best, None
        if best is None:
            task.stale_rounds += 1
            return False
        task.champion, task.error, task.version, task.stale_rounds = best.model, best.error, task.version + 1, 0
        task.head = h.tagged_hash(
            VERSION_TAG, task.head, task.version.to_bytes(4, "little"), best.model.hash(task.data.dim), best.miner
        )
        return True
