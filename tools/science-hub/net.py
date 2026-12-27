"""The science hub (coordinator) over HTTP and an opt-in worker for CPU and GPU miners.

    python -I tools/science-hub/net.py hub    <data dir> (<new ledger> | --state <dir>) [--port 8791] [--round 60] [--tasks storm,9001]
    python -I tools/science-hub/net.py worker <data dir> --opt-in [--url http://127.0.0.1:8791] [--device auto|cpu|gpu]
                                              [--threads 1] [--units 3]

A worker computes only when its owner starts it with `--opt-in`; it mines nothing, is paid nothing and sends nothing but its
results. Every signed request carries a MAC with the worker's key. A new identity costs nothing, so contribution counts are a
record, not an account.

The hub listens on the loopback address unless told otherwise (`--listen`); to take workers from other machines, put a TLS
reverse proxy in front of it, or give it `--cert` and `--key` (a worker trusts a private certificate with `--ca`). Nothing has
been deployed. With `--state` it keeps its ledger and its counts over a restart; that folder holds the workers' keys. It
suspends itself (HTTP 503) while a limit is passed: node late or unreachable, server load, free disk, size of its folder, bytes
of the day. Nothing in a node or a miner depends on it.

Public, unsigned, cached: `GET /health`, `GET /v1/public/stats`, `GET /v1/public/workers/<public id>`, `GET /status`.
`GET /data/<sha256>` gives a records file, only for the tasks whose sources allow redistribution: a worker is given another task
only if it says it holds the file (`hardware.have`). `POST /history` gives a worker its own counts.
"""

from __future__ import annotations

import argparse
import hashlib
import hmac
import http.client
import json
import os
import re
import secrets
import shutil
import sqlite3
import ssl
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import NamedTuple

sys.path.insert(0, str(Path(__file__).resolve().parent))
import backends as B  # noqa: E402
import datasets as D  # noqa: E402
import science as S  # noqa: E402

HOST = "127.0.0.1"
MAX_BODY = 512 * 1024
MAX_REPLY = 256 * 1024
MAX_DATA = 32 * 1024 * 1024
MAX_WORKERS = 50_000
MAX_CONNECTIONS = 64
KEPT_RECENT = 20_000
SHOWN_RECENT = 20
ACTIVE_SECONDS = 600
CACHE_SECONDS = 5.0
CHECK_SECONDS = 10.0
GOOD_CHECKS_TO_RESUME = 3
COVERAGE_PER_THREAD = 10
UNIT_SECONDS = 1800.0  # a unit handed out stays good across rounds this long: a cold or slow card is not cut by a round's end
OPEN_SECONDS = 120.0  # a challenge waits this long before it counts as unanswered
SLOW_SECONDS = 120.0  # a card whose unit took longer than this gets a smaller one next time...
GPU_SMALLEST = 512  # ...never below this
SEGMENT_BYTES = 64 * 1024 * 1024  # the ledger is compressed and archived when it passes this
WARN_AT = 0.8  # of the state folder's limit; and at 1.25 times the free-disk floor
COUNTED = ("issued", "validated", "rejected", "stale")

# What a volunteer is told about a task. `serve`: the sources allow the records file to be given out (public domain or credit
# only). The others (labels from a catalogue without a licence, terms not read, "unmodified" reuse only) must be built locally.
TASK_INFO = {
    "1003": ("Heavy rain", "Trains a small model that estimates the chance of heavy rain from NOAA station data.", True),
    "1004": ("Cyclones", "Trains a small model that estimates the rapid intensification of a cyclone.", False),
    "8006": ("Exoplanets", "Trains a small model that sorts TESS planet candidates; it discovers nothing by itself.", False),
    "8010": ("Exoplanets", "Trains a small model that sorts TESS planet candidates from the shape of their light curve.", False),
    "9001": ("Space weather", "Trains a small model of geomagnetic activity (NASA OMNI2; Kp from GFZ, CC BY 4.0).", True),
    "9004": ("Exoplanets", "Trains a small model that sorts Kepler planet candidates.", False),
    "15001": ("Finance", "Trains a small model of large exchange-rate moves from ECB reference rates; not advice.", False),
    "23012": ("Particle physics", "Trains a small model on pairs of muons from CMS open data.", True),
    "storm": ("Space weather", "Trains a small model that warns of a geomagnetic storm within 24 hours.", True),
    # records prepared by the Discovery Engine (`python -m engine hub-tasks`); ECB statistics are reusable unmodified only
    "engine-atm04": ("Cyclones", "Trains a small model that estimates whether a cyclone's wind rises fast in the next 24 hours, "
                                 "on records prepared by the Discovery Engine from NOAA IBTrACS.", True),
    "engine-swx01": ("Space weather", "Trains a small model that estimates whether a day reaches the level of a geomagnetic "
                                      "storm, from GFZ Kp of the days before (CC BY 4.0), renewed as new days arrive.", True),
    "engine-fin01": ("Finance", "Trains a small model that estimates an unusually large daily exchange-rate move, on records "
                                "prepared by the Discovery Engine from ECB reference rates.", False),
}


def base_name(name: str) -> str:
    """The task of a version the Discovery Engine published after the install ("engine-atm04-1a2b3c4d")."""
    return re.sub(r"^(engine-[a-z0-9]+)-[0-9a-f]{8}$", r"\1", name)


COVERAGE_INFO = ("Exoplanets", "Injects synthetic transits into real TESS light curves and searches them, to measure what the "
                               "search can find; it discovers nothing.")

SCHEMA_STATS = "swanomaly.science.stats/1"
SCHEMA_WORKER = "swanomaly.science.worker/1"

TABLES = """
CREATE TABLE IF NOT EXISTS workers(miner TEXT PRIMARY KEY, public TEXT UNIQUE, key TEXT, hardware TEXT, gpu INTEGER,
                                   first_seen INTEGER, last_seen INTEGER, validated INTEGER DEFAULT 0);
CREATE INDEX IF NOT EXISTS workers_seen ON workers(last_seen);
CREATE TABLE IF NOT EXISTS counts(miner TEXT, task TEXT, issued INTEGER DEFAULT 0, validated INTEGER DEFAULT 0,
                                  rejected INTEGER DEFAULT 0, stale INTEGER DEFAULT 0, champions INTEGER DEFAULT 0,
                                  gain_ppm INTEGER DEFAULT 0, PRIMARY KEY(miner, task));
CREATE TABLE IF NOT EXISTS totals(task TEXT PRIMARY KEY, issued INTEGER DEFAULT 0, validated INTEGER DEFAULT 0,
                                  rejected INTEGER DEFAULT 0, stale INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS recent(n INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT, task TEXT, miner TEXT, state TEXT,
                                  at INTEGER);
CREATE INDEX IF NOT EXISTS recent_miner ON recent(miner, task_id);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value INTEGER);
"""


class Refused(Exception):
    pass


class CoverageUnit(NamedTuple):
    task: str
    first: int
    count: int


def about(name: str) -> dict:
    domain, use, _ = TASK_INFO.get(base_name(name), ("Unlisted", "A training task of this hub.", False))
    return {"domain": domain, "use": use}


def served(name: str) -> bool:
    return TASK_INFO.get(base_name(name), ("", "", False))[2]


def public_id(miner: bytes) -> str:
    """A worker's name in public answers: derived from its identity, not the identity used in requests, and no key."""
    return S.tagged("swanomaly/v1/science/public", miner).hex()[:16]


def mac(key: bytes, path: str, body: bytes) -> str:
    return hmac.new(key, path.encode() + b"\n" + body, hashlib.sha256).hexdigest()


def hex32(value: object) -> bytes:
    raw = bytes.fromhex(value) if isinstance(value, str) and len(value) == 64 else b""
    if len(raw) != 32:
        raise ValueError("expected 32 bytes")
    return raw


def integer(value: object, low: int, high: int) -> int:
    if type(value) is not int or not low <= value <= high:
        raise ValueError("integer out of range")
    return value


class Guard:
    """The limits under which the hub works. A limit left at zero (or no node address) is not watched."""

    def __init__(self, folder: Path | None = None, node_rpc: str = "", max_tip_age: float = 900.0, max_load: float = 0.0,
                 min_free_gb: float = 0.0, max_state_gb: float = 0.0, max_gb_day: float = 0.0) -> None:
        self.folder, self.node_rpc, self.max_tip_age = folder, node_rpc, max_tip_age
        self.max_load, self.min_free_gb = max_load, min_free_gb
        self.max_state_gb, self.max_gb_day = max_state_gb, max_gb_day

    def tip_age(self) -> float:
        call = {"jsonrpc": "2.0", "id": 1, "method": "get_header", "params": {}}
        request = urllib.request.Request(self.node_rpc, json.dumps(call).encode(), {"Content-Type": "application/json"})
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with opener.open(request, timeout=5) as response:
            stamp = json.loads(response.read(MAX_REPLY))["result"]["header"]["timestamp"]
        return time.time() - (stamp / 1000 if stamp > 10**11 else stamp)

    def reason(self, bytes_today: int) -> str | None:
        if self.node_rpc:
            try:
                if self.tip_age() > self.max_tip_age:
                    return "node_late"
            except (OSError, ValueError, KeyError, TypeError):
                return "node_unreachable"
        if self.max_load and hasattr(os, "getloadavg") and os.getloadavg()[0] / (os.cpu_count() or 1) > self.max_load:
            return "server_load"
        if self.min_free_gb and shutil.disk_usage(self.folder or ".").free < self.min_free_gb * 1e9:
            return "disk_low"
        if self.max_state_gb and self.folder and self.used() > self.max_state_gb * 1e9:
            return "state_full"
        if self.max_gb_day and bytes_today > self.max_gb_day * 1e9:
            return "bandwidth"
        return None


    def used(self) -> int:
        """Bytes of the state folder, the local archive included."""
        return sum(p.stat().st_size for p in self.folder.rglob("*") if p.is_file())

    def warnings(self) -> list[str]:
        """Said before a limit stops the hub."""
        out = []
        if self.max_state_gb and self.folder and self.used() > WARN_AT * self.max_state_gb * 1e9:
            out.append("state_80_percent")
        if self.min_free_gb and shutil.disk_usage(self.folder or ".").free < self.min_free_gb * 1e9 / WARN_AT:
            out.append("disk_low_soon")
        return out


class Service:
    def __init__(self, hub: S.Hub, state: Path | None = None, guard: Guard | None = None,
                 segment_bytes: int = SEGMENT_BYTES, archive_to: Path | None = None) -> None:
        self.hub = hub
        self.state, self.segment_bytes, self.archive_to = state, segment_bytes, archive_to
        self.warnings: list[str] = []
        self.archive_failed = False
        self.guard = guard or Guard()
        self.secret = secrets.token_bytes(32)
        self.lock = threading.RLock()  # the hub's state and the database are touched under it only
        self.units: dict[bytes, S.Unit | CoverageUnit | None] = {}  # being computed, or None once submitted this round
        self.issued_at: dict[bytes, float] = {}
        self.challenged_at: dict[bytes, float] = {}
        self.pace: dict[bytes, int] = {}  # a slow card's unit size, until it is fast again or the hub restarts
        self.unit_seconds, self.open_seconds = UNIT_SECONDS, OPEN_SECONDS
        self.pending: dict[bytes, tuple[S.Submission, int, bytes, list[int]]] = {}  # challenged, not yet opened
        self.worked: set[str] = set()
        self.next_unit = hub.last_unit + 1
        self.round = 0
        self.started = time.time()
        self.suspended: str | None = None
        self.good_checks = GOOD_CHECKS_TO_RESUME
        self.traffic = [time.strftime("%Y-%m-%d", time.gmtime()), 0]
        self.traffic_lock = threading.Lock()
        self.cache: dict[str, tuple[float, dict | None]] = {}
        path = ":memory:"
        if state:
            state.mkdir(parents=True, exist_ok=True)
            path = str(state / "state.db")
        self.db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        if state:
            os.chmod(path, 0o600)  # it holds the workers' keys
            self.db.execute("PRAGMA journal_mode=WAL")
            self.db.execute("PRAGMA synchronous=NORMAL")
        self.db.executescript(TABLES)
        kept = self.db.execute("SELECT value FROM meta WHERE key = ?", ("bytes:" + self.traffic[0],)).fetchone()
        self.traffic[1] = kept[0] if kept else 0

    def close(self) -> None:
        with self.lock:
            self.db.close()

    # -- limits

    def add_bytes(self, count: int) -> None:
        with self.traffic_lock:
            today = time.strftime("%Y-%m-%d", time.gmtime())
            if today != self.traffic[0]:
                self.traffic = [today, 0]
            self.traffic[1] += count

    def watch(self) -> str | None:
        """Checks the limits: suspends at once, resumes after a few good checks in a row."""
        with self.traffic_lock:
            day, used = self.traffic
        with self.lock:
            self.db.execute("INSERT OR REPLACE INTO meta VALUES (?, ?)", ("bytes:" + day, used))
        why = self.guard.reason(used)
        self.warnings = self.guard.warnings() + (["archive_failed"] if self.archive_failed else [])
        if why:
            self.suspended, self.good_checks = why, 0
        else:
            self.good_checks += 1
            if self.good_checks >= GOOD_CHECKS_TO_RESUME:
                self.suspended = None
        return self.suspended

    def health(self) -> dict:
        return {"state": "suspended" if self.suspended else "running", "reason": self.suspended, "round": self.round,
                "tasks": len(self.hub.tasks), "uptime_s": int(time.time() - self.started), "warnings": self.warnings}

    # -- workers and counts

    def register(self, msg: dict) -> dict:
        hardware = msg.get("hardware")
        if not isinstance(hardware, dict):
            raise ValueError("hardware")
        coverage = hardware.get("coverage")
        kept = {"gpu": hardware.get("gpu") is True, "threads": integer(hardware.get("threads", 1), 1, 1024),
                "coverage": {str(k)[:64]: str(v)[:128] for k, v in list(coverage.items())[:16]}
                if isinstance(coverage, dict) else {}}
        have = hardware.get("have", [])
        if not isinstance(have, list) or len(have) > 64:
            raise ValueError("have")
        kept["have"] = [hex32(x).hex() for x in have]
        if "max_candidates" in hardware:  # a volunteer's own limit on time and graphics memory
            kept["max_candidates"] = integer(hardware["max_candidates"], 1, S.GPU_CANDIDATES)
        self._make_room()
        miner, key, now = secrets.token_bytes(32), secrets.token_bytes(32), int(time.time())
        self.db.execute("INSERT INTO workers(miner, public, key, hardware, gpu, first_seen, last_seen) VALUES (?,?,?,?,?,?,?)",
                        (miner.hex(), public_id(miner), key.hex(), json.dumps(kept), kept["gpu"], now, now))
        self.db.execute("INSERT OR IGNORE INTO meta VALUES ('since', ?)", (now,))
        self.db.execute("INSERT INTO meta VALUES ('seen_total', 1) ON CONFLICT(key) DO UPDATE SET value = value + 1")
        return {"miner": miner.hex(), "key": key.hex(), "public_id": public_id(miner)}

    def _make_room(self) -> None:
        """When full, the identities longest unseen that never had a validated unit are forgotten. The totals keep."""
        if self.db.execute("SELECT COUNT(*) FROM workers").fetchone()[0] < MAX_WORKERS:
            return
        gone = self.db.execute("SELECT miner FROM workers WHERE validated = 0 ORDER BY last_seen LIMIT 1000").fetchall()
        if not gone:
            raise Refused("full")
        for table in ("workers", "counts", "recent"):
            self.db.executemany(f"DELETE FROM {table} WHERE miner = ?", gone)
        for (name,) in gone:
            miner = bytes.fromhex(name)
            for kept in (self.units, self.issued_at, self.challenged_at, self.pending, self.pace):
                kept.pop(miner, None)

    def known(self, miner: bytes) -> tuple[bytes, dict] | None:
        row = self.db.execute("SELECT key, hardware FROM workers WHERE miner = ?", (miner.hex(),)).fetchone()
        return (bytes.fromhex(row[0]), json.loads(row[1])) if row else None

    def seen(self, miner: bytes) -> None:
        self.db.execute("UPDATE workers SET last_seen = ? WHERE miner = ?", (int(time.time()), miner.hex()))

    def _count(self, miner: bytes, task: str, column: str) -> None:
        assert column in COUNTED
        self.db.execute(f"INSERT INTO counts(miner, task, {column}) VALUES (?, ?, 1) "
                        f"ON CONFLICT(miner, task) DO UPDATE SET {column} = {column} + 1", (miner.hex(), task))
        self.db.execute(f"INSERT INTO totals(task, {column}) VALUES (?, 1) "
                        f"ON CONFLICT(task) DO UPDATE SET {column} = {column} + 1", (task,))
        if column == "validated":
            self.db.execute("UPDATE workers SET validated = validated + 1 WHERE miner = ?", (miner.hex(),))

    def _state(self, miner: bytes, task_id: str, state: str) -> None:
        self.db.execute("UPDATE recent SET state = ?, at = ? WHERE miner = ? AND task_id = ?",
                        (state, int(time.time()), miner.hex(), task_id))

    def _issued(self, miner: bytes, task: str, task_id: str) -> None:
        self._count(miner, task, "issued")
        n = self.db.execute("INSERT INTO recent(task_id, task, miner, state, at) VALUES (?,?,?,'issued',?)",
                            (task_id, task, miner.hex(), int(time.time()))).lastrowid
        if n % 1_000 == 0:
            self.db.execute("DELETE FROM recent WHERE n < ?", (n - KEPT_RECENT,))

    def _judged(self, miner: bytes, task: str, task_id: str, verdict: str) -> None:
        column = {"ok": "validated", "stale_champion": "stale"}.get(verdict, "rejected")
        self._count(miner, task, column)
        self._state(miner, task_id, column)

    # -- work

    def task(self, miner: bytes, _: dict) -> dict:
        if self.hub.banned(miner):
            raise Refused("banned")
        kept = self.units.get(miner)
        if isinstance(kept, S.Unit) and kept.champion.id() != self.hub.tasks[kept.task].champion.id():
            del self.units[miner]  # from an earlier round, and the champion has moved since: not worth computing now
        if miner not in self.units:
            unit = self.units[miner] = self._assign(miner)
            self.issued_at[miner] = time.monotonic()
            self._issued(miner, unit.task, f"{unit.task}-{unit.first if isinstance(unit, CoverageUnit) else unit.unit_no}")
        unit = self.units[miner]
        if unit is None:
            raise Refused("round_done")
        if isinstance(unit, CoverageUnit):
            return {"kind": "coverage", "task": unit.task, "domain": COVERAGE_INFO[0], "use": COVERAGE_INFO[1],
                    "data": self.hub.coverage[unit.task].engine.data_sha256, "first": unit.first, "count": unit.count}
        records = self.hub.tasks[unit.task].records
        return {"task": unit.task, **about(unit.task), "data": records.sha256, "bytes": len(records.raw),
                "unit_no": unit.unit_no, "count": unit.count, "steps": unit.steps, "batch": unit.batch,
                "hidden": unit.champion.hidden, "weights": list(unit.champion.weights)}

    def _assign(self, miner: bytes):
        """A search unit, or draws of a coverage task this worker can compute (same curves): a CPU without a GPU gets
        coverage every other time, a GPU is kept for the search. A worker is never turned away for lacking a GPU."""
        hardware = self.known(miner)[1]
        beacon = S.tagged("round", self.secret, self.round.to_bytes(8, "little"))
        able = sorted(name for name, sha in hardware["coverage"].items()
                      if name in self.hub.coverage and self.hub.coverage[name].engine.data_sha256 == sha)
        draw = S.tagged("kind", beacon, miner)[0]
        usable = [n for n, t in self.hub.tasks.items() if served(n) or t.records.sha256 in hardware["have"]]
        if able and (not usable or (not hardware["gpu"] and draw % 2)):
            name = able[draw % len(able)]
            count = COVERAGE_PER_THREAD * min(hardware["threads"], 10)
            return CoverageUnit(name, *self.hub.coverage_range(name, count))
        if not usable:
            raise Refused("nothing_to_compute")
        name = self.hub.assign(miner, beacon, usable)
        self.next_unit += 1
        size = S.unit_size(hardware)
        size = min(size, hardware.get("max_candidates", size), self.pace.get(miner, size))
        return self.hub.unit(name, self.next_unit - 1, size)

    def submit(self, miner: bytes, msg: dict) -> dict:
        unit = self.units.get(miner)
        if unit is None:
            raise Refused("no_unit")
        if isinstance(unit, CoverageUnit):
            records = msg["records"]
            if not isinstance(records, list) or len(records) > 1024:
                raise ValueError("records")
            self.units[miner] = None
            verdict = self.hub.submit_coverage(unit.task, miner, unit.first, unit.count, records, secrets.token_bytes(32))
            self._judged(miner, unit.task, f"{unit.task}-{unit.first}", verdict)
            return {"verdict": verdict}
        weights = msg["weights"]
        if not isinstance(weights, list) or len(weights) > 4096:
            raise ValueError("weights")
        model = S.Model(integer(msg["hidden"], 0, 32), tuple(integer(w, S.m.I32_MIN, S.m.I32_MAX) for w in weights))
        sub = S.Submission(unit.task, miner, unit.unit_no, hex32(msg["champion"]), hex32(msg["root"]),
                           integer(msg["best"], 0, unit.count - 1), model, integer(msg["error"], 0, (1 << 63) - 1))
        self.units[miner] = None
        now = time.monotonic()
        if self.known(miner)[1]["gpu"]:
            took = now - self.issued_at.get(miner, now)
            if took > SLOW_SECONDS:
                self.pace[miner] = max(GPU_SMALLEST, unit.count // 2)
            elif took < SLOW_SECONDS / 4 and miner in self.pace:
                self.pace[miner] = min(S.GPU_CANDIDATES, unit.count * 2)
        if miner in self.pending:  # the earlier challenge was left behind
            before, count, beacon, _ = self.pending.pop(miner)
            self._verdict(before, count, beacon, lambda _: None)
        beacon = secrets.token_bytes(32)  # drawn after the commitment
        indices = self.hub.challenge(beacon, sub, unit.count)
        self.pending[miner] = (sub, unit.count, beacon, indices)
        self.challenged_at[miner] = now
        self._state(miner, f"{sub.task}-{sub.unit_no}", "pending")
        return {"challenge": indices}

    def open(self, miner: bytes, msg: dict) -> dict:
        if miner not in self.pending:
            raise Refused("no_challenge")
        openings = msg["openings"]
        if not isinstance(openings, list) or len(openings) > 64:
            raise ValueError("openings")
        parsed = []
        for o in openings:
            proof = o["proof"]
            if not isinstance(proof, list) or len(proof) > 32:
                raise ValueError("proof")
            parsed.append((hex32(o["model"]), integer(o["error"], 0, (1 << 63) - 1),
                           [(left is True, hex32(sibling)) for left, sibling in proof]))
        sub, count, beacon, _ = self.pending.pop(miner)
        return {"verdict": self._verdict(sub, count, beacon, lambda _: parsed)}

    def _verdict(self, sub: S.Submission, count: int, beacon: bytes, opening) -> str:
        verdict = self.hub.submit(sub, count, beacon, opening)
        self._judged(sub.miner, sub.task, f"{sub.task}-{sub.unit_no}", verdict)
        if verdict != "stale_champion":
            self.worked.add(sub.task)
        return verdict

    def close_round(self) -> list[str]:
        """A challenge left unanswered too long is judged as such. A unit still being computed outlives the round, up to
        `unit_seconds`. A task nobody worked on is not counted as stale."""
        with self.lock:
            now = time.monotonic()
            for miner, (sub, count, beacon, _) in list(self.pending.items()):
                if now - self.challenged_at[miner] >= self.open_seconds:
                    del self.pending[miner]
                    self._verdict(sub, count, beacon, lambda _: None)
            for miner, unit in list(self.units.items()):
                if unit is not None and now - self.issued_at[miner] < self.unit_seconds:
                    continue
                if isinstance(unit, CoverageUnit):  # assigned and never returned: the same draws are given out again
                    self.hub.coverage_lost(unit.task, unit.first, unit.count)
                del self.units[miner]
                self.issued_at.pop(miner, None)
            moved = []
            for name in sorted(self.worked):
                task = self.hub.tasks.get(name)
                if task is None:  # coverage: no model to move
                    continue
                before, best = task.error, task.best
                if self.hub.close_round(name):
                    moved.append(name)
                    gain = (before - task.error) * 1_000_000 // task.records.baseline()
                    self.db.execute("UPDATE counts SET champions = champions + 1, gain_ppm = gain_ppm + ? "
                                    "WHERE miner = ? AND task = ?", (gain, best[1].miner.hex(), name))
            self.worked.clear()
            self.round += 1
            self.archive()
            return moved

    def archive(self) -> None:
        """Between rounds: compresses a ledger that has grown, and copies segments out when a folder for them is given."""
        ledger = self.hub.ledger.path
        if not (self.state and ledger and ledger.exists()):
            return
        try:
            if ledger.stat().st_size >= self.segment_bytes:
                segment = self.hub.rotate()
                print(f"ledger archived: {segment.name}, {segment.stat().st_size} bytes", flush=True)
            if self.archive_to:
                keep = int(self.guard.max_state_gb * 1e9 / 2) if self.guard.max_state_gb else 2 * 10**9
                S.offload(ledger.parent / "archive", self.archive_to, keep)
            self.archive_failed = False
        except OSError as why:  # nothing is removed unless its copy was verified
            self.archive_failed = True
            print(f"ALERT: archiving failed: {why}", flush=True)

    # -- answers

    def history(self, miner: bytes, _: dict) -> dict:
        """One worker's counts. `refused` counts every verdict other than "ok", the stale ones included. `gain_ppm`: error
        taken off by the models this identity moved, in millionths of the task's baseline, on the selection records (a gain
        there is not yet a gain on new data)."""
        tasks = {}
        for name, ok, bad, stale, champions, gain in self.db.execute(
                "SELECT task, validated, rejected, stale, champions, gain_ppm FROM counts WHERE miner = ?", (miner.hex(),)):
            if ok + bad + stale:
                tasks[name] = {"units": ok + bad + stale, "accepted": ok, "champions": champions, "gain_ppm": gain}
        units = sum(t["units"] for t in tasks.values())
        accepted = sum(t["accepted"] for t in tasks.values())
        return {"public_id": public_id(miner), "units": units, "accepted": accepted, "refused": units - accepted,
                "champions": sum(t["champions"] for t in tasks.values()), "tasks": tasks}

    def data(self, sha256: str) -> bytes | None:
        for name, task in self.hub.tasks.items():
            if task.records.sha256 == sha256 and served(name):
                return task.records.raw
        return None

    def status(self) -> dict:
        coverage = {name: {"draws": c.archived + len(c.records), "handed_out": c.next} for name, c in sorted(self.hub.coverage.items())}
        identities, gpus = self.db.execute("SELECT COUNT(*), COALESCE(SUM(gpu), 0) FROM workers").fetchone()
        return {"round": self.round, "identities": identities, "coverage": coverage, "gpu_identities": gpus,
                "tasks": {name: {**about(name), "data": t.records.sha256, "version": t.version,
                                 "model": t.champion.id().hex(), "error": t.error, "baseline": t.records.baseline(),
                                 "saturated": t.stale >= S.SATURATED_AFTER}
                          for name, t in sorted(self.hub.tasks.items())}}

    def cached(self, key: str, build) -> dict | None:
        """A public answer at most `CACHE_SECONDS` old; an older one rather than waiting for a verification to end."""
        kept = self.cache.get(key)
        if kept and kept[0] > time.monotonic():
            return kept[1]
        if not self.lock.acquire(blocking=kept is None):
            return kept[1]
        try:
            value = build()
        finally:
            self.lock.release()
        if len(self.cache) > 1_000:
            self.cache.clear()
        self.cache[key] = (time.monotonic() + CACHE_SECONDS, value)
        return value

    def _recent(self, where: str, arguments: tuple) -> list[dict]:
        rows = self.db.execute("SELECT recent.task_id, recent.task, workers.public, recent.state, recent.at FROM recent "
                               f"JOIN workers ON workers.miner = recent.miner {where} ORDER BY recent.n DESC LIMIT ?",
                               (*arguments, SHOWN_RECENT))
        return [{"task_id": i, "kind": t, "worker": w, "state": s, "at": a} for i, t, w, s, a in rows]

    def _kinds(self, rows) -> tuple[dict, list[dict]]:
        total, kinds = dict.fromkeys(COUNTED, 0), []
        for name, issued, ok, bad, stale in rows:
            for column, value in zip(COUNTED, (issued, ok, bad, stale)):
                total[column] += value
            info = about(name) if name not in self.hub.coverage else {"domain": COVERAGE_INFO[0], "use": COVERAGE_INFO[1]}
            kinds.append({"kind": name, "title": f"{info['domain']}: {info['use']}", "returned": ok + bad + stale,
                          "validated": ok, "rejected": bad, "stale": stale})
        return total, kinds

    def _tasks_block(self, total: dict, pending: int) -> dict:
        return {"issued": total["issued"], "returned": total["validated"] + total["rejected"] + total["stale"],
                "validated": total["validated"], "rejected": total["rejected"], "stale": total["stale"],
                "pending_validation": pending}

    def public_stats(self) -> dict:
        total, kinds = self._kinds(self.db.execute(
            "SELECT task, issued, validated, rejected, stale FROM totals ORDER BY task"))
        meta = dict(self.db.execute("SELECT key, value FROM meta WHERE key IN ('since', 'seen_total')"))
        now = int(time.time())
        active = self.db.execute("SELECT COUNT(*) FROM workers WHERE last_seen > ?", (now - ACTIVE_SECONDS,)).fetchone()[0]
        return {"schema": SCHEMA_STATS, "generated_at": now, "since": meta.get("since"),
                "coordinator": {"state": "suspended" if self.suspended else "running", "reason": self.suspended},
                "tasks": self._tasks_block(total, len(self.pending)),
                "workers": {"seen_total": meta.get("seen_total", 0), "active_last_10_min": active},
                "kinds": kinds, "recent": self._recent("", ())}

    def public_worker(self, name: str) -> dict | None:
        row = self.db.execute("SELECT miner, first_seen, last_seen FROM workers WHERE public = ?", (name,)).fetchone()
        if not row:
            return None
        miner, first, last = row
        total, kinds = self._kinds(self.db.execute(
            "SELECT task, issued, validated, rejected, stale FROM counts WHERE miner = ? ORDER BY task", (miner,)))
        return {"schema": SCHEMA_WORKER, "worker": name, "first_seen": first, "last_seen": last,
                "tasks": self._tasks_block(total, int(bytes.fromhex(miner) in self.pending)), "kinds": kinds,
                "recent": self._recent("WHERE recent.miner = ?", (miner,))}


class Server(ThreadingHTTPServer):
    """A thread a connection, so that a slow client holds nobody, and no more than `MAX_CONNECTIONS` of them."""

    daemon_threads = True
    request_queue_size = 256  # connections waiting to be taken: the default of 5 resets workers that arrive together

    def __init__(self, *args) -> None:
        self.slots = threading.BoundedSemaphore(MAX_CONNECTIONS)
        super().__init__(*args)

    def process_request(self, request, client_address) -> None:
        if not self.slots.acquire(blocking=False):
            self.shutdown_request(request)
            return
        super().process_request(request, client_address)

    def process_request_thread(self, request, client_address) -> None:
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.slots.release()

    def handle_error(self, *_: object) -> None:
        pass  # a broken connection or handshake is the client's affair


def server(service: Service, port: int, cert: Path | None = None, key: Path | None = None, host: str = HOST) -> Server:
    routes = {"/task": service.task, "/submit": service.submit, "/open": service.open, "/history": service.history}

    class Handler(BaseHTTPRequestHandler):
        timeout = 10

        def log_message(self, *_: object) -> None:
            pass

        def send(self, code: int, body: bytes, kind: str = "application/json", max_age: int = 0) -> None:
            self.send_response(code)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            if max_age:
                self.send_header("Cache-Control", f"public, max-age={max_age}")
            self.end_headers()
            self.wfile.write(body)
            service.add_bytes(len(body))

        def reply(self, code: int, value: dict, max_age: int = 0) -> None:
            self.send(code, json.dumps(value).encode(), max_age=max_age)

        def suspended(self) -> bool:
            why = service.suspended
            if why:
                self.reply(503, {"error": "suspended", "reason": why})
            return bool(why)

        def do_GET(self) -> None:
            path = self.path.split("?", 1)[0]
            found = None
            if path == "/health":
                return self.reply(200, service.health())
            if path == "/status":
                found = service.cached("status", service.status)
            elif path == "/v1/public/stats":
                found = service.cached("stats", service.public_stats)
            elif path.startswith("/v1/public/workers/"):
                name = path.removeprefix("/v1/public/workers/")
                if len(name) == 16 and all(c in "0123456789abcdef" for c in name):
                    found = service.cached("worker:" + name, lambda: service.public_worker(name))
            elif path.startswith("/data/"):
                if self.suspended():
                    return
                raw = service.data(path.removeprefix("/data/"))
                if raw is not None:
                    return self.send(200, raw, "application/octet-stream")
            if found is None:
                return self.reply(404, {"error": "unknown"})
            self.reply(200, found, max_age=int(CACHE_SECONDS))

        def do_POST(self) -> None:
            try:
                length = int(self.headers.get("Content-Length", ""))
                if not 0 <= length <= MAX_BODY:
                    return self.reply(413, {"error": "too_large"})
                body = self.rfile.read(length)
                service.add_bytes(len(body))
                if self.suspended():
                    return
                msg = json.loads(body)
                if not isinstance(msg, dict):
                    raise ValueError("not an object")
                with service.lock:
                    code, value = self.answer(msg, body)
                self.reply(code, value)
            except (ValueError, KeyError, TypeError, RecursionError):
                self.reply(400, {"error": "bad_request"})

        def answer(self, msg: dict, body: bytes) -> tuple[int, dict]:
            try:
                if self.path == "/register":
                    return 200, service.register(msg)
                miner = hex32(self.headers.get("X-Miner"))
                known = service.known(miner)
                if known is None or not hmac.compare_digest(mac(known[0], self.path, body), self.headers.get("X-Mac", "")):
                    return 403, {"error": "bad_mac"}
                route = routes.get(self.path)
                if route is None:
                    return 404, {"error": "unknown"}
                service.seen(miner)
                return 200, route(miner, msg)
            except Refused as why:
                return 409, {"error": str(why)}

    listener = Server((host, port), Handler)
    if cert:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.minimum_version = ssl.TLSVersion.TLSv1_2
        context.load_cert_chain(cert, key)
        # The handshake waits for the connection's own thread, which has a time limit: a silent client holds nobody.
        listener.socket = context.wrap_socket(listener.socket, server_side=True, do_handshake_on_connect=False)
    return listener


class Worker:
    def __init__(self, url: str, data: dict[str, D.Records], backend, threads: int = 1, coverage=None,
                 ca: Path | None = None, max_candidates: int = 0) -> None:
        """`coverage` maps a task name to (engine, function computing a list of draw numbers)."""
        parts = urllib.parse.urlsplit(url)
        if not (parts.scheme == "https" or (parts.scheme == "http" and parts.hostname in (HOST, "localhost"))):
            raise ValueError("plain HTTP only to this machine; another machine needs https")
        self.url, self.data, self.backend = url.rstrip("/"), data, backend
        context = ssl.create_default_context()
        if ca:
            context.load_verify_locations(cafile=str(ca))
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}),
                                                  urllib.request.HTTPSHandler(context=context))
        self.sent = self.received = 0
        self.compute_seconds = 0.0
        self.coverage = coverage or {}
        hardware = {"gpu": backend.name == "cuda", "threads": threads,
                    "coverage": {name: engine.data_sha256 for name, (engine, _) in self.coverage.items()},
                    "have": [records.sha256 for records in data.values()]}
        if max_candidates:
            hardware["max_candidates"] = max_candidates
        code, reply = self.post("/register", {"hardware": hardware}, signed=False)
        if code != 200:
            raise RuntimeError(f"registration refused: {reply}")
        self.miner, self.key = hex32(reply["miner"]), hex32(reply["key"])
        self.public_id = str(reply.get("public_id", ""))

    def post(self, path: str, msg: dict, signed: bool = True) -> tuple[int, dict]:
        body = json.dumps(msg).encode()
        headers = {"Content-Type": "application/json"}
        if signed:
            headers |= {"X-Miner": self.miner.hex(), "X-Mac": mac(self.key, path, body)}
        request = urllib.request.Request(self.url + path, body, headers)
        try:
            with self.opener.open(request, timeout=300) as response:
                code, raw = response.status, response.read(MAX_REPLY)
        except urllib.error.HTTPError as error:
            code, raw = error.code, error.read(MAX_REPLY)
        self.sent += len(body)
        self.received += len(raw)
        return code, json.loads(raw)

    def fetch(self, name: str, sha256: str) -> D.Records | None:
        """The records of a task from the hub, if it may give them out, checked against the announced hash."""
        try:
            with self.opener.open(f"{self.url}/data/{hex32(sha256).hex()}", timeout=300) as response:
                raw = response.read(MAX_DATA + 1)
        except urllib.error.HTTPError:
            return None
        self.received += len(raw)
        if len(raw) > MAX_DATA or hashlib.sha256(raw).hexdigest() != sha256:
            return None
        self.data[name] = D.Records(raw)
        return self.data[name]

    def prepare(self) -> tuple[S.Work, dict] | str:
        """Asks for a unit and computes it. Returns the work and the message to submit, or why there is none."""
        code, task = self.post("/task", {})
        if code != 200:
            return task["error"]
        if task.get("kind") == "coverage":
            engine, many = self.coverage[task["task"]]
            if engine.data_sha256 != task["data"]:
                return "no_data"
            first, count = integer(task["first"], 0, 1 << 62), integer(task["count"], 1, 1024)
            started = time.perf_counter()
            done = many(range(first, first + count))
            self.compute_seconds += time.perf_counter() - started
            return None, {"records": done}
        records = self.data.get(task["task"])
        if records is None or records.sha256 != task["data"]:
            records = self.fetch(task["task"], task["data"])
        if records is None:
            return "no_data"
        champion = S.Model(integer(task["hidden"], 0, 32), tuple(task["weights"]))
        if len(champion.weights) != S.m.params(records.dim, champion.hidden):
            return "bad_task"
        unit = S.Unit(task["task"], integer(task["unit_no"], 0, 1 << 62), integer(task["count"], 1, S.GPU_CANDIDATES),
                      integer(task["steps"], 1, 65_536), integer(task["batch"], 1, 16), champion)
        started = time.perf_counter()
        work = S.compute(records, unit, self.miner, self.backend)
        self.compute_seconds += time.perf_counter() - started
        s = work.submission
        return work, {"champion": s.champion_hash.hex(), "root": s.root.hex(), "best": s.best,
                      "hidden": s.model.hidden, "weights": list(s.model.weights), "error": s.error}

    def answer(self, work: S.Work | None, message: dict) -> str:
        code, reply = self.post("/submit", message)
        if code != 200:
            return reply["error"]
        if work is None:  # coverage: the hub judges what it received
            return reply["verdict"]
        indices = [integer(j, 0, len(work.leaves) - 1) for j in reply["challenge"]]
        openings = [{"model": h.hex(), "error": e, "proof": [[left, sib.hex()] for left, sib in proof]}
                    for h, e, proof in work.open(indices)]
        code, reply = self.post("/open", {"openings": openings})
        return reply["verdict"] if code == 200 else reply["error"]

    def unit(self) -> str:
        prepared = self.prepare()
        return prepared if isinstance(prepared, str) else self.answer(*prepared)


# A hub that is down, restarting or cut off: urllib's errors are OSError, a connection closed mid-answer is HTTPException.
UNREACHABLE = (OSError, http.client.HTTPException)
RETRY_FIRST, RETRY_MOST = 5.0, 60.0


def reach(call, pause=time.sleep):
    """The result of `call`, asked again, more and more rarely, while the hub cannot be reached."""
    wait = RETRY_FIRST
    while True:
        try:
            return call()
        except UNREACHABLE as why:
            print(f"hub unreachable ({why}): trying again in {wait:.0f} s", flush=True)
            pause(wait)
            wait = min(wait * 2, RETRY_MOST)


def load(directory: Path, tasks: str) -> dict[str, D.Records]:
    manifest = json.loads((directory / "manifest.json").read_text())
    # Without `tasks`, what the folder holds: a volunteer need not have every file, the hub gives out some.
    names = tasks.split(",") if tasks else [n for n in sorted(manifest) if (directory / f"{n}.selection.srec").exists()]
    return {name: D.load(directory, name) for name in names}


def coverage_engine(sdisc: Path, curves: Path):
    """The injection engine of the Discovery repository (needs its libraries: run in its image)."""
    sys.path.insert(0, str(sdisc))
    from sdisc.dist import injections

    return injections, injections.Engine(curves)


def pick_backend(device: str, threads: int):
    """The GPU when asked for or available; otherwise the CPU. A CPU is never turned away."""
    if device in ("auto", "gpu"):
        try:
            return B.Cuda()
        except (OSError, RuntimeError) as why:
            if device == "gpu":
                raise
            print(f"no usable GPU ({why}): computing on the CPU")
    return B.verifier(threads)


def low_priority() -> None:
    if sys.platform == "win32":
        import ctypes

        kernel32 = ctypes.windll.kernel32
        kernel32.GetCurrentProcess.restype = ctypes.c_void_p
        kernel32.SetPriorityClass.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), 0x4000)
    else:
        os.nice(10)


def run_hub(service: Service, listener: Server, round_seconds: float) -> None:
    threading.Thread(target=listener.serve_forever, daemon=True).start()
    closes, check, state, warned = time.monotonic() + round_seconds, 0.0, None, []
    while True:
        time.sleep(1)
        now = time.monotonic()
        if now >= check:
            check = now + CHECK_SECONDS
            why = service.watch()
            if why != state:
                state = why
                print(f"suspended: {why}" if why else "running again", flush=True)
            if service.warnings != warned:
                warned = service.warnings
                print(f"ALERT: {', '.join(warned)}" if warned else "warnings cleared", flush=True)
        if state:  # the round waits: nobody is blamed for an answer the hub would have refused
            closes = now + round_seconds
        elif now >= closes:
            moved = service.close_round()
            print(f"round {service.round} closed, champions moved: {moved}", flush=True)
            closes = now + round_seconds


def check_state(state: Path, elsewhere: tuple[Path, ...] = (), data: Path | None = None, backend=None) -> str:
    """The restore test of a state folder or of a copy of it: the chain from event 0, the database, and with `data` every
    champion recomputed on a CPU. Changes nothing; ValueError says what is wrong."""
    events = S.read_history(state / "ledger.jsonl", elsewhere)
    if not events:
        raise ValueError("no event")
    out = [f"chain: {len(events)} events, head {events[-1]['hash']}"]
    db = sqlite3.connect(f"file:{(state / 'state.db').resolve().as_posix()}?mode=ro", uri=True)
    try:
        answer = db.execute("PRAGMA integrity_check").fetchone()[0]
        if answer != "ok":
            raise ValueError(f"state.db: {answer}")
        workers = db.execute("SELECT COUNT(*) FROM workers").fetchone()[0]
    except sqlite3.DatabaseError as why:
        raise ValueError(f"state.db: {why}") from why
    finally:
        db.close()
    out.append(f"database: sound, {workers} identities")
    if data:
        names = {e["task"] for e in events if e["type"] == "task"}
        records = {n: D.load(data, n) for n in names}
        done = S.replay(events, records, backend or B.verifier())
        out.append(f"champions recomputed: {done['champions_recomputed']}")
    return "\n".join(out)


def main() -> None:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="role", required=True)
    hub_args = sub.add_parser("hub")
    hub_args.add_argument("data", type=Path)
    hub_args.add_argument("ledger", type=Path, nargs="?", help="a new ledger file, for a run that is not kept")
    hub_args.add_argument("--state", type=Path, help="folder of the ledger and the counts, continued after a restart")
    hub_args.add_argument("--listen", default=HOST)
    hub_args.add_argument("--port", type=int, default=8791)
    hub_args.add_argument("--round", type=float, default=60.0)
    hub_args.add_argument("--tasks", default="")
    hub_args.add_argument("--steps", type=int, default=S.STEPS)
    hub_args.add_argument("--threads", type=int, default=2)
    hub_args.add_argument("--cert", type=Path)
    hub_args.add_argument("--key", type=Path)
    hub_args.add_argument("--node-rpc", default="", help="address of this server's node: suspend while it is late")
    hub_args.add_argument("--max-tip-age", type=float, default=900.0, help="seconds")
    hub_args.add_argument("--max-load", type=float, default=0.0, help="one-minute load per core")
    hub_args.add_argument("--min-free-gb", type=float, default=0.0)
    hub_args.add_argument("--max-state-gb", type=float, default=0.0)
    hub_args.add_argument("--max-gb-day", type=float, default=0.0, help="bytes received and sent, per UTC day")
    hub_args.add_argument("--segment-mb", type=float, default=SEGMENT_BYTES / 2**20, help="archive the ledger beyond this")
    hub_args.add_argument("--archive-to", type=Path, help="mounted folder that receives a verified copy of each segment")
    verify_args = sub.add_parser("verify", help="restore test of a state folder or a copy of it; exit 1 if it fails")
    verify_args.add_argument("state", type=Path)
    verify_args.add_argument("--data", type=Path, help="data folder: recompute every champion as well")
    verify_args.add_argument("--archive", type=Path, action="append", default=[], help="where moved segments are")
    for p in (hub_args, worker_args := sub.add_parser("worker")):
        p.add_argument("--sdisc", type=Path, help="src folder of the Discovery repository, for injection units")
        p.add_argument("--curves", type=Path, help="its data folder (light curves and cross-match lists)")
    worker_args.add_argument("data", type=Path)
    worker_args.add_argument("--opt-in", action="store_true", required=True,
                             help="you volunteer this machine for scientific computing")
    worker_args.add_argument("--url", default=f"http://{HOST}:8791")
    worker_args.add_argument("--device", choices=("auto", "cpu", "gpu"), default="auto")
    worker_args.add_argument("--threads", type=int, default=1)
    worker_args.add_argument("--units", type=int, default=1)
    worker_args.add_argument("--tasks", default="")
    worker_args.add_argument("--ca", type=Path, help="certificate of a hub that signs its own")
    worker_args.add_argument("--max-candidates", type=int, default=0)
    args = parser.parse_args()
    if args.role == "verify":
        try:
            print(check_state(args.state, tuple(args.archive), args.data))
        except (ValueError, OSError, KeyError) as why:
            print(f"FAILED: {why}")
            sys.exit(1)
        return
    data = load(args.data, args.tasks)
    low_priority()
    engine = module = None
    if args.sdisc and args.curves:
        module, engine = coverage_engine(args.sdisc, args.curves)
    if args.role == "worker":
        coverage = {}
        if engine:
            if args.threads > 1:
                processes = module.pool(args.curves, args.threads, engine.data_sha256)
                coverage[engine.name] = (engine, lambda ks: processes.map(module._draw, ks, chunksize=1))
            else:
                coverage[engine.name] = (engine, lambda ks: [engine.compute(k) for k in ks])
        backend = pick_backend(args.device, args.threads)
        worker = reach(lambda: Worker(args.url, data, backend, args.threads, coverage, args.ca, args.max_candidates))
        print(f"worker {worker.public_id} on {worker.backend.name}")
        done = 0
        while done < args.units:
            verdict = reach(worker.unit)
            if verdict in ("round_done", "suspended"):
                time.sleep(2 if verdict == "round_done" else 60)
                continue
            print(verdict, flush=True)
            if verdict in ("banned", "no_data", "bad_task"):
                return
            done += 1
        print(f"computed {worker.compute_seconds:.1f} s, sent {worker.sent} bytes, received {worker.received}")
        return
    if bool(args.ledger) == bool(args.state):
        parser.error("give a new ledger file, or --state")
    if args.state:
        args.state.mkdir(parents=True, exist_ok=True)
        os.chmod(args.state, 0o700)
    ledger = args.state / "ledger.jsonl" if args.state else args.ledger
    hub = S.Hub(B.verifier(args.threads), ledger, steps=integer(args.steps, 1, 65_536), resume=bool(args.state))
    for name, records in data.items():
        hub.add(name, records)
    if engine:
        hub.add_coverage(engine)
    guard = Guard(args.state, args.node_rpc, args.max_tip_age, args.max_load, args.min_free_gb, args.max_state_gb,
                  args.max_gb_day)
    service = Service(hub, args.state, guard, int(args.segment_mb * 2**20), args.archive_to)
    service.watch()
    listener = server(service, args.port, args.cert, args.key, args.listen)
    print(f"hub on {args.listen}:{args.port}, checking with {hub.backend.name}, tasks {sorted(data)}", flush=True)
    run_hub(service, listener, args.round)


if __name__ == "__main__":
    main()
