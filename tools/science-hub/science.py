"""Off-consensus science hub: work units for CPU and GPU miners, verification without a GPU, a replayable ledger.

Nothing here touches consensus, rewards or a block; no unit is paid.

A **unit** is a set of candidate models of one task. Candidate `j` is a pure function of public values (data hash, current
champion, miner, unit number, `j`): learning rate, clip, start (the champion or a fresh model), shape, and the stream of
training records. A miner trains every candidate of his unit, commits to all of them (Merkle root) and sends the best one.
The hub scores it, recomputes a sample drawn **after** the commitment, and recomputes the winner before it replaces the
champion. All of it on a CPU.

Hardware only changes **how many** candidates a unit holds: a candidate is the same calculation everywhere, so a GPU result
is checked bit for bit by a CPU.
"""

from __future__ import annotations

import gzip
import hashlib
import json
import os
import struct
import time
import zlib
from dataclasses import dataclass, field
from pathlib import Path

import backends as B
import datasets as D

m = D.m

STEPS = 2_048
BATCH = 16
HIDDEN_CHOICES = (0, 8, 16, 32)
CPU_CANDIDATES_PER_THREAD = 8
CPU_CANDIDATES_MAX = 64
GPU_CANDIDATES = 8_192  # about what keeps one mobile GPU busy; see the results document
MARGIN = 1_024  # the champion changes only for a gain above 1 part in this
STRIKES_TO_BAN = 2
SATURATED_AFTER = 3  # rounds without a gain

SEED_TAG = "swanomaly/v1/science/unit"
CANDIDATE_TAG = "swanomaly/v1/science/candidate"
LEAF_TAG = "swanomaly/v1/science/leaf"
AUDIT_TAG = "swanomaly/v1/science/audit"
ASSIGN_TAG = "swanomaly/v1/science/assign"
LEDGER_TAG = "swanomaly/v1/science/ledger"
MODEL_TAG = "swanomaly/v1/science/model"


def tagged(tag: str, *parts: bytes) -> bytes:
    """SHA-256 of a domain tag and length-prefixed parts. The science layer's own hashes: nothing here is a chain hash."""
    d = hashlib.sha256()
    for part in (tag.encode(), *parts):
        d.update(len(part).to_bytes(4, "little"))
        d.update(part)
    return d.digest()


def model_id(hidden: int, weights) -> bytes:
    return tagged(MODEL_TAG, hidden.to_bytes(4, "little"), struct.pack(f"<{len(weights)}i", *weights))


def fresh_weights(dim: int, hidden: int, seed: bytes) -> tuple[int, ...]:
    """A logistic model starts at zero; a network at small values (about +-0.125) from `seed`."""
    n = m.params(dim, hidden)
    if hidden == 0:
        return (0,) * n
    raw = hashlib.shake_256(seed).digest(2 * n)
    return tuple(m.div_trunc(v - 32_768, 4) for v in struct.unpack(f"<{n}H", raw))


@dataclass(frozen=True)
class Model:
    hidden: int
    weights: tuple[int, ...]

    def id(self) -> bytes:
        return model_id(self.hidden, self.weights)

    def chain_hash(self, dim: int) -> str:
        """The identifier the chain would give this model (`intnet::Model::hash`); needs BLAKE3."""
        return m.model_hash(dim, self.hidden, list(self.weights)).hex()


def zero_model(dim: int) -> Model:
    return Model(0, (0,) * (dim + 1))


def unit_size(hardware: dict) -> int:
    """Candidates of a unit for what a miner declares. A CPU always gets work; a GPU only gets more of the same."""
    if hardware.get("gpu"):
        return GPU_CANDIDATES
    threads = hardware.get("threads", 1)
    threads = threads if type(threads) is int and threads > 0 else 1
    return min(CPU_CANDIDATES_MAX, CPU_CANDIDATES_PER_THREAD * threads)


def audits(count: int) -> int:
    """Candidates the hub recomputes in a unit, whatever the verdict on the best one."""
    return 1 + count // 256


def unit_seed(data_sha256: str, champion_hash: bytes, miner: bytes, unit_no: int) -> bytes:
    return tagged(SEED_TAG, bytes.fromhex(data_sha256), champion_hash, miner, unit_no.to_bytes(8, "little"))


def derive(dim: int, champion: Model, seed: bytes, j: int) -> B.Job:
    """Candidate `j` of a unit. Nothing in it is chosen by the miner."""
    d = tagged(CANDIDATE_TAG, seed, j.to_bytes(4, "little"))
    lr = 1 << (10 + d[0] % 7)
    clip = 1 << (14 + d[1] % 5)
    if d[2] % 4 == 0:
        hidden = HIDDEN_CHOICES[d[3] % len(HIDDEN_CHOICES)]
        weights = fresh_weights(dim, hidden, d)
    else:
        hidden, weights = champion.hidden, champion.weights
    return B.Job(lr, clip, int.from_bytes(d[8:16], "little"), hidden, weights)


def leaf(seed: bytes, j: int, model_hash: bytes, error: int) -> bytes:
    return tagged(LEAF_TAG, seed, j.to_bytes(4, "little"), model_hash, error.to_bytes(16, "little"))


def merkle_leaf(value: bytes) -> bytes:
    return hashlib.sha256(b"\x00" + value).digest()


def merkle_node(left: bytes, right: bytes) -> bytes:
    return hashlib.sha256(b"\x01" + left + right).digest()


def merkle_proofs(leaves: list[bytes]):
    """The root of the tree (an odd last node is promoted) and a function giving the proof of a leaf."""
    levels = [[merkle_leaf(x) for x in leaves]]
    while len(levels[-1]) > 1:
        level = levels[-1]
        nxt = [merkle_node(level[i], level[i + 1]) for i in range(0, len(level) - 1, 2)]
        if len(level) % 2:
            nxt.append(level[-1])
        levels.append(nxt)

    def proof(index: int) -> list[tuple[bool, bytes]]:
        out = []
        for level in levels[:-1]:
            sibling = index ^ 1
            if sibling < len(level):
                out.append((sibling < index, level[sibling]))
            index //= 2
        return out

    return levels[-1][0], proof


def merkle_check(root: bytes, value: bytes, proof: list[tuple[bool, bytes]]) -> bool:
    node = merkle_leaf(value)
    for left, sibling in proof:
        node = merkle_node(sibling, node) if left else merkle_node(node, sibling)
    return node == root


@dataclass(frozen=True)
class Unit:
    task: str
    unit_no: int
    count: int
    steps: int
    batch: int
    champion: Model


@dataclass(frozen=True)
class Submission:
    task: str
    miner: bytes
    unit_no: int
    champion_hash: bytes
    root: bytes
    best: int
    model: Model
    error: int


@dataclass
class Work:
    """What a miner keeps of a unit until the hub has answered."""

    submission: Submission
    hashes: list[bytes]
    errors: list[int]
    leaves: list[bytes]
    proof: object

    def open(self, indices: list[int]) -> list[tuple[bytes, int, list]]:
        return [(self.hashes[j], self.errors[j], self.proof(j)) for j in indices]


def compute(records: D.Records, unit: Unit, miner: bytes, backend) -> Work:
    """The miner's work."""
    champion_hash = unit.champion.id()
    seed = unit_seed(records.sha256, champion_hash, miner, unit.unit_no)
    jobs = [derive(records.dim, unit.champion, seed, j) for j in range(unit.count)]
    results = backend.run(records, jobs, unit.batch, unit.steps)
    models = [Model(job.hidden, r.weights) for job, r in zip(jobs, results)]
    errors = [r.error for r in results]
    hashes = [x.id() for x in models]
    leaves = [leaf(seed, j, hashes[j], errors[j]) for j in range(unit.count)]
    best = min(range(unit.count), key=lambda j: (errors[j], j))
    root, proof = merkle_proofs(leaves)
    sub = Submission(unit.task, miner, unit.unit_no, champion_hash, root, best, models[best], errors[best])
    return Work(sub, hashes, errors, leaves, proof)


class Ledger:
    """Append-only, hash-chained record of everything the hub decided. One JSON object per line. An existing file is never
    overwritten; with `resume` it is verified and continued."""

    def __init__(self, path: Path | None, resume: bool = False) -> None:
        self.path = path
        self.head = bytes(32)
        self.count = 0
        self.first = 0  # sequence of the first event of the file: above 0 once earlier ones have been archived
        self.resumed = bool(path and path.exists())
        if self.resumed and not resume:
            raise FileExistsError(f"{path}: a ledger is never overwritten")

    def replay(self):
        """The events already on disk, verified, one at a time. Leaves the ledger ready to be continued."""
        if not self.resumed:
            return
        with self.path.open("rb+") as f:  # a line cut short by a crash was never acted on: it is removed
            data_end = f.seek(0, 2)
            if data_end:
                f.seek(data_end - 1)
                if f.read(1) != b"\n":
                    f.seek(0)
                    f.truncate(f.read().rfind(b"\n") + 1)
        for number, event in enumerate(iter_ledger(self.path)):
            if not number:
                self.first = event["seq"]
            self.head, self.count = bytes.fromhex(event["hash"]), event["seq"] + 1
            yield event

    def add(self, event: dict) -> None:
        event = {"seq": self.count, "previous": self.head.hex(), **event}
        self.head = tagged(LEDGER_TAG, canonical(event))
        event["hash"] = self.head.hex()
        self.count += 1
        if self.path:
            with open(self.path, "a", encoding="ascii", newline="\n") as f:
                f.write(canonical(event).decode() + "\n")


    def rotate(self, state: dict) -> Path:
        """Compresses the file into `archive/` beside it and starts a new one whose first event, a checkpoint, carries `state`
        and continues the chain. The old file is replaced only once the compressed copy has been read back: stopping half way
        loses nothing."""
        data = self.path.read_bytes()
        archive = self.path.parent / "archive"
        archive.mkdir(exist_ok=True)
        segment = archive / f"ledger-{self.first:012d}-{self.count - 1:012d}.jsonl.gz"
        part = segment.with_suffix(".part")
        _write(part, gzip.compress(data, 6, mtime=0))
        if gzip.decompress(part.read_bytes()) != data:
            raise OSError(f"{part}: does not read back")
        os.replace(part, segment)
        for other in segments(archive):  # left by a rotation that stopped before the ledger was replaced
            if other != segment and other.name.split("-")[1] == segment.name.split("-")[1]:
                if data.startswith(gzip.decompress(other.read_bytes())):
                    other.unlink()
                else:
                    other.rename(other.with_suffix(".conflict"))
        event = {"seq": self.count, "previous": self.head.hex(), "type": "checkpoint", **state}
        head = tagged(LEDGER_TAG, canonical(event))
        new = self.path.with_suffix(".new")
        _write(new, canonical({**event, "hash": head.hex()}) + b"\n")
        os.replace(new, self.path)
        self.first, self.head, self.count = self.count, head, self.count + 1
        return segment


def _write(path: Path, data: bytes) -> None:
    with path.open("wb") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())


def segments(archive: Path) -> list[Path]:
    """The archived segments of a ledger, oldest first (their names carry the sequence numbers)."""
    return sorted(archive.glob("ledger-*.jsonl.gz"))


def file_sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while block := f.read(1 << 20):
            h.update(block)
    return h.hexdigest()


def offload(archive: Path, destination: Path, keep_bytes: int) -> list[str]:
    """Copies every segment to `destination` (a mounted backup folder), then removes local ones, oldest first, only while they
    hold more than `keep_bytes` and only after the copy has the same hash. Each removal is noted in `archive/moved.log`."""
    destination.mkdir(parents=True, exist_ok=True)
    local = segments(archive)
    for path in local:
        there = destination / path.name
        if not there.exists() or there.stat().st_size != path.stat().st_size:
            part = there.with_suffix(".part")
            _write(part, path.read_bytes())
            os.replace(part, there)
    size, removed = sum(p.stat().st_size for p in local), []
    for path in local:
        if size <= keep_bytes:
            break
        digest = file_sha256(path)
        if file_sha256(destination / path.name) != digest:
            raise OSError(f"{destination / path.name}: differs from the local segment, which is kept")
        with (archive / "moved.log").open("a", encoding="utf-8") as log:
            log.write(f"{int(time.time())} {path.name} {digest} {destination}\n")
        size -= path.stat().st_size
        path.unlink()
        removed.append(path.name)
    return removed


def canonical(value: dict) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()


def iter_ledger(path: Path):
    """The events of one ledger file or archived segment while its chain holds, else ValueError. A file starts the ledger
    (event 0) or follows an archived segment (a checkpoint, whose `previous` is that segment's last hash)."""
    seq, head = 0, bytes(32)
    opener = gzip.open if path.suffix == ".gz" else open
    try:
        with opener(path, "rt", encoding="ascii") as lines:
            for number, line in enumerate(lines):
                if not line.endswith("\n"):
                    break  # being written (or cut by a crash): nothing was done on it
                event = json.loads(line)
                claimed = event.pop("hash")
                if not number and event.get("type") == "checkpoint":
                    seq, head = event["seq"], bytes.fromhex(event["previous"])
                previous, head = head, tagged(LEDGER_TAG, canonical(event))
                if event["seq"] != seq or (seq and event["previous"] != previous.hex()) or head.hex() != claimed:
                    raise ValueError(f"{path}: the chain breaks at line {number + 1}")
                seq += 1
                yield {**event, "hash": claimed}
    except (gzip.BadGzipFile, EOFError, zlib.error, UnicodeDecodeError) as why:
        raise ValueError(f"{path}: unreadable ({why})") from why


def read_ledger(path: Path) -> list[dict]:
    """The events of a ledger file whose chain holds, else ValueError."""
    return list(iter_ledger(path))


def iter_history(ledger: Path, elsewhere: tuple[Path, ...] = ()):
    """Every event since the first: the archived segments (beside the ledger or in the folders of `elsewhere`), then the ledger.
    ValueError if a segment is missing, altered or does not follow the one before."""
    found = {p.name: p for folder in (*elsewhere, ledger.parent / "archive") for p in segments(folder)}
    start = next(iter_ledger(ledger), None)
    first = start["seq"] if start else 0
    seq, head = 0, ""
    # A segment from `first` on was left by a rotation that stopped half way: the ledger still holds those lines.
    for path in [found[n] for n in sorted(found) if int(n.split("-")[1]) < first] + [ledger]:
        for event in iter_ledger(path):
            if event["seq"] != seq or (seq and event["previous"] != head):
                raise ValueError(f"{path}: does not follow event {seq - 1}: a segment is missing or altered")
            seq, head = seq + 1, event["hash"]
            yield event


def read_history(ledger: Path, elsewhere: tuple[Path, ...] = ()) -> list[dict]:
    return list(iter_history(ledger, elsewhere))


@dataclass
class Task:
    records: D.Records
    champion: Model
    error: int
    version: int = 0
    stale: int = 0
    best: tuple[int, Submission] | None = None  # (ledger sequence of the unit, submission)
    used: dict = field(default_factory=dict)  # miner -> highest unit number judged: one entry a miner, however long it runs


@dataclass
class Coverage:
    """A coverage task: draws numbered from 0, each a pure function of public values (see `sdisc.dist.injections`).
    `engine` gives `name`, `data_sha256`, `compute(k)`, `plan(k)`, `valid(record, k)` and `same(a, b)`."""

    engine: object
    next: int = 0
    lost: list = field(default_factory=list)  # ranges handed out and never returned: given out again, first
    records: dict = field(default_factory=dict)
    archived: int = 0  # draws whose records are in archived segments only


def coverage_audits(count: int) -> int:
    return min(count, max(2, -(-count // 10)))


class Hub:
    """The verifier. It never searches, it only checks, and it never needs a GPU."""

    def __init__(self, backend=None, ledger: Path | None = None, steps: int = STEPS, batch: int = BATCH,
                 resume: bool = False) -> None:
        self.backend = backend or B.verifier()
        if self.backend.name == "cuda":
            raise ValueError("the hub checks on a CPU: that is the point")
        self.ledger = Ledger(ledger, resume)
        self.steps, self.batch = steps, batch
        self.tasks: dict[str, Task] = {}
        self.coverage: dict[str, Coverage] = {}
        self.strikes: dict[bytes, int] = {}
        self.recomputed = 0
        self.seconds = 0.0
        self.last_unit = -1
        self._past_tasks: dict[str, dict] = {}
        self._past_draws: dict[str, dict] = {}
        for event in self.ledger.replay():
            self._remember(event)

    def _remember(self, e: dict) -> None:
        """What a resumed hub takes from one event of its ledger."""
        if e["type"] == "checkpoint":
            self.last_unit = max(self.last_unit, e["last_unit"])
            self.strikes = {bytes.fromhex(k): v for k, v in e["strikes"].items()}
            self._past_tasks = {n: {"data": t["data"], "error": t["error"], "version": t["version"], "used": {},
                                    "champion": Model(t["hidden"], tuple(t["weights"])) if "weights" in t else None}
                                for n, t in e["tasks"].items()}
            self._past_draws = {n: {"data": c["data"], "records": {}, "next": c["next"], "start": c["next"],
                                    "lost": c["lost"], "kept": c["kept"]} for n, c in e["coverage"].items()}
        elif e["type"] == "task":
            self._past_tasks[e["task"]] = {"data": e["data"], "champion": None, "error": e["error"], "version": 0,
                                           "used": {}}
        elif e["type"] == "champion":
            self._past_tasks[e["task"]].update(champion=Model(e["hidden"], tuple(e["weights"])), error=e["error"],
                                               version=e["version"])
        elif e["type"] == "unit":
            used, miner = self._past_tasks[e["task"]]["used"], bytes.fromhex(e["miner"])
            used[miner] = max(used.get(miner, -1), e["unit"])
            self.last_unit = max(self.last_unit, e["unit"])
        elif e["type"] == "coverage_task":
            self._past_draws[e["task"]] = {"data": e["data"], "records": {}, "next": 0}
        elif e["type"] == "coverage":
            past = self._past_draws[e["task"]]
            past["next"] = max(past["next"], e["first"] + e["count"])
            past["records"].update({e["first"] + i: r for i, r in enumerate(e["records"])})
        if e["type"] in ("unit", "coverage") and e["verdict"] != "ok":
            miner = bytes.fromhex(e["miner"])
            self.strikes[miner] = self.strikes.get(miner, 0) + 1

    def add(self, name: str, records: D.Records) -> None:
        past = self._past_tasks.get(name)
        if past:
            if past["data"] != records.sha256:
                raise ValueError(f"{name}: the data are not those of this ledger; start a new one")
            champion = past["champion"] or zero_model(records.dim)
            if self._score(records, champion) != past["error"]:
                raise ValueError(f"{name}: the champion of the ledger does not have the score it records")
            self.tasks[name] = Task(records, champion, past["error"], past["version"], used=past["used"])
            return
        champion = zero_model(records.dim)
        error = self._score(records, champion)
        self.tasks[name] = Task(records, champion, error)
        self.ledger.add({"type": "task", "task": name, "data": records.sha256, "inputs": records.dim,
                         "steps": self.steps, "batch": self.batch, "model": champion.id().hex(),
                         "error": error})

    def checkpoint(self) -> dict:
        """Everything a resumed hub needs from the events so far."""
        def model(m_: Model | None) -> dict:
            return {} if m_ is None else {"hidden": m_.hidden, "weights": list(m_.weights)}

        tasks = {n: {"data": p["data"], "error": p["error"], "version": p["version"], **model(p["champion"])}
                 for n, p in self._past_tasks.items()}
        tasks |= {n: {"data": t.records.sha256, "error": t.error, "version": t.version, **model(t.champion)}
                  for n, t in self.tasks.items()}
        coverage = {n: {"data": p["data"], "next": p["next"], "lost": p.get("lost", []), "kept": p.get("kept", 0)}
                    for n, p in self._past_draws.items()}
        coverage |= {n: {"data": c.engine.data_sha256, "next": c.next, "lost": [list(r) for r in c.lost],
                         "kept": c.archived + len(c.records)} for n, c in self.coverage.items()}
        return {"last_unit": self.last_unit, "strikes": {k.hex(): v for k, v in self.strikes.items()},
                "tasks": tasks, "coverage": coverage}

    def rotate(self) -> Path:
        """Archives the ledger. Only between rounds: a champion's unit and the champion stay in the same segment."""
        if any(t.best for t in self.tasks.values()):
            raise RuntimeError("a round is open")
        return self.ledger.rotate(self.checkpoint())

    def _score(self, records: D.Records, model: Model) -> int:
        return self.backend.run(records, [B.Job(0, 0, 0, model.hidden, model.weights)], 1, 0)[0].error

    def banned(self, miner: bytes) -> bool:
        return self.strikes.get(miner, 0) >= STRIKES_TO_BAN

    def assign(self, miner: bytes, beacon: bytes, usable: list[str] | None = None) -> str:
        """The task of a miner for a round: drawn from public values, four times more often where the model improves."""
        weights = [(t, 1 if task.stale >= SATURATED_AFTER else 4) for t, task in sorted(self.tasks.items())
                   if usable is None or t in usable]
        pick = int.from_bytes(tagged(ASSIGN_TAG, beacon, miner)[:8], "little") % sum(w for _, w in weights)
        for name, weight in weights:
            if pick < weight:
                return name
            pick -= weight
        raise AssertionError("unreachable")

    def unit(self, name: str, unit_no: int, count: int) -> Unit:
        return Unit(name, unit_no, count, self.steps, self.batch, self.tasks[name].champion)

    def challenge(self, beacon: bytes, sub: Submission, count: int) -> list[int]:
        """Candidates to open. The miner cannot know `beacon` when he commits."""
        chosen: list[int] = []
        n = 0
        while len(chosen) < min(audits(count), count):
            d = tagged(AUDIT_TAG, beacon, sub.root, sub.miner, n.to_bytes(4, "little"))
            j = int.from_bytes(d[:8], "little") % count
            if j not in chosen:
                chosen.append(j)
            n += 1
        return chosen

    def _recompute(self, task: Task, sub: Submission, wanted: list[int]) -> list[tuple[Model, int]]:
        """The candidates `wanted`, in one call: the checker reads the records once, whatever their number."""
        if not wanted:
            return []
        seed = unit_seed(task.records.sha256, sub.champion_hash, sub.miner, sub.unit_no)
        jobs = [derive(task.records.dim, task.champion, seed, j) for j in wanted]
        results = self.backend.run(task.records, jobs, self.batch, self.steps)
        self.recomputed += len(jobs)
        return [(Model(job.hidden, r.weights), r.error) for job, r in zip(jobs, results)]

    def submit(self, sub: Submission, count: int, beacon: bytes, opening) -> str:
        """`count` is the size of the unit the hub assigned; `opening(indices)` the miner's answer to the challenge.
        Returns "ok" or why not. A wrong result is a strike; so is an unanswered challenge."""
        task = self.tasks.get(sub.task)
        if task is None:
            return "unknown_task"
        if self.banned(sub.miner):
            return "banned"
        records = task.records
        if sub.champion_hash != task.champion.id():
            return "stale_champion"
        if sub.unit_no <= task.used.get(sub.miner, -1):  # the hub numbers units upwards
            return "unit_reused"
        hidden = sub.model.hidden
        if (hidden not in {*HIDDEN_CHOICES, task.champion.hidden} or len(sub.model.weights) != m.params(records.dim, hidden)
                or not 0 <= sub.best < count or any(not m.I32_MIN <= w <= m.I32_MAX for w in sub.model.weights)):
            return "bad_shape"
        task.used[sub.miner] = sub.unit_no
        self.last_unit = max(self.last_unit, sub.unit_no)
        indices = self.challenge(beacon, sub, count)
        verdict = self._check(task, sub, indices, opening)
        if verdict != "ok":
            self.strikes[sub.miner] = self.strikes.get(sub.miner, 0) + 1
        seq = self.ledger.count
        self.ledger.add({"type": "unit", "task": sub.task, "miner": sub.miner.hex(), "unit": sub.unit_no, "count": count,
                         "champion": sub.champion_hash.hex(), "root": sub.root.hex(), "best": sub.best,
                         "model": sub.model.id().hex(), "error": sub.error, "audited": indices,
                         "verdict": verdict})
        if verdict == "ok" and self._better(task, sub.error):
            task.best = (seq, sub)
        return verdict

    def _better(self, task: Task, error: int) -> bool:
        return error * MARGIN < task.error * (MARGIN - 1) and (task.best is None or error < task.best[1].error)

    def _check(self, task: Task, sub: Submission, indices: list[int], opening) -> str:
        if self._score(task.records, sub.model) != sub.error:
            return "wrong_score"
        # The winner is recomputed only if it would replace the champion: nothing else depends on it.
        winner = self._better(task, sub.error)
        opened = opening(indices)
        answered = opened is not None and len(opened) == len(indices)
        done = self._recompute(task, sub, ([sub.best] if winner else []) + (indices if answered else []))
        if winner and done.pop(0) != (sub.model, sub.error):
            return "not_reproducible"
        if not answered:
            return "unanswered"
        seed = unit_seed(task.records.sha256, sub.champion_hash, sub.miner, sub.unit_no)
        for j, (model_hash, error, proof), (model, mine) in zip(indices, opened, done):
            if model.id() != model_hash or mine != error:
                return "audit_failed"
            if not merkle_check(sub.root, leaf(seed, j, model_hash, error), proof):
                return "bad_proof"
            if error < sub.error:  # the miner must send the best candidate of what he committed to
                return "not_the_best"
        return "ok"

    def add_coverage(self, engine) -> None:
        self.coverage[engine.name] = task = Coverage(engine)
        past = self._past_draws.get(engine.name)
        if past:
            if past["data"] != engine.data_sha256:
                raise ValueError(f"{engine.name}: the curves are not those of this ledger; start a new one")
            task.records, task.next, task.archived = past["records"], past["next"], past.get("kept", 0)
            missing = [k for first, count in past.get("lost", []) for k in range(first, first + count)]
            for k in (*missing, *range(past.get("start", 0), task.next)):  # handed out and never kept: given out again
                if k not in task.records:
                    if task.lost and sum(task.lost[-1]) == k and task.lost[-1][1] < 100:
                        task.lost[-1] = (task.lost[-1][0], task.lost[-1][1] + 1)
                    else:
                        task.lost.append((k, 1))
            return
        self.ledger.add({"type": "coverage_task", "task": engine.name, "data": engine.data_sha256})

    def coverage_range(self, name: str, count: int) -> tuple[int, int]:
        """The next draws to compute. A range nobody returned comes back first: a miner cannot drop results he dislikes."""
        task = self.coverage[name]
        if task.lost:
            return task.lost.pop(0)
        first, task.next = task.next, task.next + count
        return first, count

    def coverage_lost(self, name: str, first: int, count: int) -> None:
        self.coverage[name].lost.append((first, count))

    def submit_coverage(self, name: str, miner: bytes, first: int, count: int, records: list, beacon: bytes) -> str:
        """Every record must be the planned draw; a sample chosen after reception is recomputed."""
        task = self.coverage[name]
        if self.banned(miner):
            self.coverage_lost(name, first, count)
            return "banned"
        engine = task.engine
        verdict, indices = "ok", []
        if len(records) != count or not all(engine.valid(r, first + i) for i, r in enumerate(records)):
            verdict = "bad_shape"
        else:
            for i, r in enumerate(records):
                file, depth, period, phase = engine.plan(first + i)
                if r["file"] != file or any(abs(r[n] - v) > 1e-6 * abs(v) + 1e-8
                                            for n, v in (("depth", depth), ("period", period), ("phase", phase))):
                    verdict = "not_the_plan"
        if verdict == "ok":
            digest = hashlib.sha256(canonical({"records": records})).digest()
            n = 0
            while len(indices) < coverage_audits(count):
                j = int.from_bytes(tagged(AUDIT_TAG, beacon, digest, miner, n.to_bytes(4, "little"))[:8], "little") % count
                if j not in indices:
                    indices.append(j)
                n += 1
            for j in indices:
                self.recomputed += 1
                if not engine.same(records[j], engine.compute(first + j)):
                    verdict = "audit_failed"
                    break
        if verdict == "ok":
            task.records.update({first + i: r for i, r in enumerate(records)})
        else:
            self.strikes[miner] = self.strikes.get(miner, 0) + 1
            self.coverage_lost(name, first, count)
        self.ledger.add({"type": "coverage", "task": name, "miner": miner.hex(), "first": first, "count": count,
                         "audited": indices, "verdict": verdict, "records": records if verdict == "ok" else []})
        return verdict

    def close_round(self, name: str) -> bool:
        """Takes the best verified candidate of the round, if any, as the new champion."""
        task = self.tasks[name]
        best, task.best = task.best, None
        if best is None:
            task.stale += 1
            return False
        seq, sub = best
        task.champion, task.error, task.version, task.stale = sub.model, sub.error, task.version + 1, 0
        self.ledger.add({"type": "champion", "task": name, "version": task.version, "unit_seq": seq,
                         "model": sub.model.id().hex(), "hidden": sub.model.hidden,
                         "weights": list(sub.model.weights), "error": sub.error})
        return True


def replay(events: list[dict], records: dict[str, D.Records], backend) -> dict:
    """Recomputes every champion of a ledger from the public values: the reproducibility check, on a CPU."""
    champions = {name: zero_model(r.dim) for name, r in records.items()}
    units = {}
    checked = 0
    for e in events:
        if e["type"] == "task":
            if e["data"] != records[e["task"]].sha256:
                raise ValueError(f"{e['task']}: other data than the ledger's")
            settings = (e["batch"], e["steps"])
        elif e["type"] == "unit":
            units[e["seq"]] = e
        elif e["type"] == "checkpoint":
            for name, t in e["tasks"].items():
                known = champions.get(name)
                if known and "weights" in t and (t["hidden"], t["weights"]) != (known.hidden, list(known.weights)):
                    raise ValueError(f"event {e['seq']}: the checkpoint of {name} is not the champion reached")
        elif e["type"] == "champion":
            unit, data = units[e["unit_seq"]], records[e["task"]]
            champion = champions[e["task"]]
            if unit["champion"] != champion.id().hex():
                raise ValueError(f"event {e['seq']}: the unit was for another champion")
            seed = unit_seed(data.sha256, bytes.fromhex(unit["champion"]), bytes.fromhex(unit["miner"]), unit["unit"])
            job = derive(data.dim, champion, seed, unit["best"])
            result = backend.run(data, [job], *settings)[0]
            model = Model(job.hidden, result.weights)
            if (model.id().hex(), result.error, list(model.weights)) != (e["model"], e["error"], e["weights"]):
                raise ValueError(f"event {e['seq']}: the champion does not reproduce")
            champions[e["task"]] = model
            checked += 1
    return {"champions_recomputed": checked,
            "models": {n: x.id().hex() for n, x in champions.items()}}


def skill(backend, records: D.Records, model: Model) -> float:
    """1 - squared error of the model / squared error of the constant training rate, on the scoring records."""
    error = backend.run(records, [B.Job(0, 0, 0, model.hidden, model.weights)], 1, 0)[0].error
    return 1.0 - error / records.baseline()
