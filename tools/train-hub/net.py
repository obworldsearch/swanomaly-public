"""The training hub over HTTP and a miner for it. The hub listens on the loopback address only (put TLS in front of it).

    python -I tools/train-hub/net.py hub   <data dir> [--port 8791] [--round 60] [--tasks 9001,15001] [--steps 32]
    python -I tools/train-hub/net.py miner <data dir> [--port 8791] [--units 3]

Differences with the in-process hub: the hub draws the audit beacon after it has the miner's commitment, gives each miner one unit per
round, and every request carries a MAC with the miner's key, so nobody can work (or be struck) in another miner's name. A new identity
costs nothing: a banned miner can register again (open point).
"""

from __future__ import annotations

import argparse
import hashlib
import hmac
import json
import secrets
import sys
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hub as H  # noqa: E402

HOST = "127.0.0.1"
MAX_BODY = 64 * 1024  # the largest model (64 inputs, 32 hidden units) is under 30 KiB as JSON
MAX_MINERS = 10_000
MAX_STEPS = 65_536


class Refused(Exception):
    pass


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


class Service:
    def __init__(self, hub: H.Hub) -> None:
        self.hub = hub
        self.secret = secrets.token_bytes(32)
        self.keys: dict[bytes, bytes] = {}
        self.units: dict[bytes, tuple[int, int] | None] = {}  # this round: assigned (table, unit), or None once submitted
        self.pending: dict[bytes, tuple[H.Submission, bytes]] = {}  # challenged, not yet opened
        self.worked: set[int] = set()
        self.next_unit = 0
        self.round = 0

    def register(self) -> dict:
        if len(self.keys) >= MAX_MINERS:
            raise Refused("full")
        miner, key = secrets.token_bytes(32), secrets.token_bytes(32)
        self.keys[miner] = key
        return {"miner": miner.hex(), "key": key.hex()}

    def task(self, miner: bytes, _: dict) -> dict:
        if self.hub.banned(miner):
            raise Refused("banned")
        if miner not in self.units:
            beacon = H.h.tagged_hash(H.CHALLENGE_TAG, b"round", self.secret, self.round.to_bytes(8, "little"))
            self.units[miner] = (self.hub.assign(miner, beacon), self.next_unit)
            self.next_unit += 1
        unit = self.units[miner]
        if unit is None:
            raise Refused("round_done")
        table_id, unit_no = unit
        t = self.hub.tasks[table_id]
        return {"table_id": table_id, "unit_no": unit_no, "data_hash": t.data.pin, "steps": H.STEPS,
                "hidden": t.champion.hidden, "weights": list(t.champion.weights)}

    def submit(self, miner: bytes, msg: dict) -> dict:
        unit = self.units.get(miner)
        if unit is None:
            raise Refused("no_unit")
        weights = msg["weights"]
        if not isinstance(weights, list):
            raise ValueError("weights")
        model = H.Model(integer(msg["hidden"], 0, 32), tuple(integer(w, H.m.I32_MIN, H.m.I32_MAX) for w in weights))
        sub = H.Submission(unit[0], hex32(msg["champion"]), miner, unit[1], hex32(msg["root"]),
                           integer(msg["best"], 0, H.CANDIDATES - 1), model, integer(msg["error"], 0, (1 << 127) - 1))
        self.units[miner] = None
        beacon = secrets.token_bytes(32)  # drawn after the commitment
        j = self.hub.audit(beacon, sub)
        if j is None:
            return self._verdict(sub, beacon, None)
        self.pending[miner] = (sub, beacon)
        return {"challenge": j}

    def open(self, miner: bytes, msg: dict) -> dict:
        if miner not in self.pending:
            raise Refused("no_challenge")
        proof = msg["proof"]
        if not isinstance(proof, list) or len(proof) > 8:
            raise ValueError("proof")
        opening = (hex32(msg["model_hash"]), integer(msg["error"], 0, (1 << 127) - 1),
                   [(left is True, hex32(sibling)) for left, sibling in proof])
        sub, beacon = self.pending.pop(miner)
        return self._verdict(sub, beacon, lambda _: opening)

    def _verdict(self, sub: H.Submission, beacon: bytes, opening) -> dict:
        verdict = self.hub.submit(sub, beacon, opening)
        if verdict == "ok":
            self.worked.add(sub.table_id)
        return {"verdict": verdict}

    def close_round(self) -> list[int]:
        """A challenge left unopened is a strike. A task nobody worked on is not counted as stale."""
        for miner in self.pending:
            self.hub._strike(miner, "unanswered")
        moved = [t for t in sorted(self.worked) if self.hub.close_round(t)]
        self.pending.clear()
        self.units.clear()
        self.worked.clear()
        self.round += 1
        return moved

    def status(self) -> dict:
        saturated = set(self.hub.saturated())
        return {"round": self.round, "miners": len(self.keys), "tasks": {
            str(t): {"version": task.version, "head": task.head.hex(), "saturated": t in saturated}
            for t, task in sorted(self.hub.tasks.items())}}


def server(service: Service, port: int) -> HTTPServer:
    """One request at a time: the hub's state is never touched by two threads."""
    routes = {"/task": service.task, "/submit": service.submit, "/open": service.open}

    class Handler(BaseHTTPRequestHandler):
        timeout = 10

        def log_message(self, *_: object) -> None:
            pass

        def reply(self, code: int, value: dict) -> None:
            body = json.dumps(value).encode()
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            if self.path == "/status":
                self.reply(200, service.status())
            else:
                self.reply(404, {"error": "unknown"})

        def do_POST(self) -> None:
            try:
                length = int(self.headers.get("Content-Length", ""))
                if not 0 <= length <= MAX_BODY:
                    return self.reply(413, {"error": "too_large"})
                body = self.rfile.read(length)
                if self.path == "/register":
                    return self.reply(200, service.register())
                miner = hex32(self.headers.get("X-Miner"))
                key = service.keys.get(miner)
                if key is None or not hmac.compare_digest(mac(key, self.path, body), self.headers.get("X-Mac", "")):
                    return self.reply(403, {"error": "bad_mac"})
                route = routes.get(self.path)
                if route is None:
                    return self.reply(404, {"error": "unknown"})
                msg = json.loads(body)
                if not isinstance(msg, dict):
                    raise ValueError("not an object")
                return self.reply(200, route(miner, msg))
            except Refused as why:
                self.reply(409, {"error": str(why)})
            except (ValueError, KeyError, TypeError, RecursionError):
                self.reply(400, {"error": "bad_request"})

    return HTTPServer((HOST, port), Handler)


class Miner:
    def __init__(self, port: int, data: dict[int, H.Data]) -> None:
        self.url = f"http://{HOST}:{port}"
        self.data = data
        self.sent = self.received = 0
        _, reply = self.post("/register", {}, signed=False)
        self.miner, self.key = bytes.fromhex(reply["miner"]), bytes.fromhex(reply["key"])

    def post(self, path: str, msg: dict, signed: bool = True) -> tuple[int, dict]:
        body = json.dumps(msg).encode()
        headers = {"Content-Type": "application/json"}
        if signed:
            headers |= {"X-Miner": self.miner.hex(), "X-Mac": mac(self.key, path, body)}
        request = urllib.request.Request(self.url + path, body, headers)
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))  # loopback: no proxy
        try:
            with opener.open(request, timeout=60) as response:
                code, raw = response.status, response.read()
        except urllib.error.HTTPError as error:
            code, raw = error.code, error.read()
        self.sent += len(body)
        self.received += len(raw)
        return code, json.loads(raw)

    def prepare(self) -> tuple[H.Work, dict] | str:
        """Asks for a unit and computes it. Returns the work and the message to submit, or why there is none."""
        code, task = self.post("/task", {})
        if code != 200:
            return task["error"]
        data = self.data.get(task["table_id"])
        if data is None or data.pin != task["data_hash"]:
            return "no_data"
        H.STEPS = integer(task["steps"], 1, MAX_STEPS)
        champion = H.Model(task["hidden"], tuple(task["weights"]))
        work = H.mine(data, champion, self.miner, task["unit_no"])
        s = work.submission
        return work, {"champion": s.champion_hash.hex(), "root": s.root.hex(), "best": s.best,
                      "hidden": s.model.hidden, "weights": list(s.model.weights), "error": s.error}

    def answer(self, work: H.Work, message: dict) -> str:
        code, reply = self.post("/submit", message)
        if code == 200 and "challenge" in reply:
            model_hash, error, proof = work.open(reply["challenge"])
            code, reply = self.post("/open", {"model_hash": model_hash.hex(), "error": error,
                                              "proof": [[left, sibling.hex()] for left, sibling in proof]})
        return reply["verdict"] if code == 200 else reply["error"]

    def unit(self) -> str:
        prepared = self.prepare()
        return prepared if isinstance(prepared, str) else self.answer(*prepared)


def load(directory: Path, tasks: str) -> dict[int, H.Data]:
    ids = [int(t) for t in tasks.split(",")] if tasks else list(H.TASKS)
    return {t: H.Data(directory / f"{t}.rds") for t in ids}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("role", choices=("hub", "miner"))
    parser.add_argument("data", type=Path)
    parser.add_argument("--port", type=int, default=8791)
    parser.add_argument("--round", type=float, default=60.0)
    parser.add_argument("--tasks", default="")
    parser.add_argument("--steps", type=int, default=H.STEPS)
    parser.add_argument("--units", type=int, default=1)
    args = parser.parse_args()
    data = load(args.data, args.tasks)
    if args.role == "miner":
        miner = Miner(args.port, data)
        done = 0
        while done < args.units:
            verdict = miner.unit()
            print(verdict)
            if verdict == "round_done":
                time.sleep(2)
            elif verdict in ("banned", "no_data"):
                return
            else:
                done += 1
        print(f"sent {miner.sent} bytes, received {miner.received}")
        return
    H.STEPS = integer(args.steps, 1, MAX_STEPS)
    hub = H.Hub()
    for d in data.values():
        hub.add(d)
    service = Service(hub)
    listener = server(service, args.port)
    listener.timeout = 1
    print(f"hub on {HOST}:{args.port}, tasks {sorted(data)}")
    closes = time.monotonic() + args.round
    while True:
        listener.handle_request()
        if time.monotonic() >= closes:
            print(f"round {service.round} closed, champions moved: {service.close_round()}")
            closes = time.monotonic() + args.round


if __name__ == "__main__":
    main()
