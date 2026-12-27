"""Measures the hub with simulated miners, one after the other on this machine (protocol of 2026-12-24).

    python -I tools/train-hub/bench.py <data dir> <out dir> --miners 100 [--tasks 9001,9004] [--seconds 100]

Stops after `--seconds` and saves where it was; run the same command again to continue. `--report` prints the tables.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hub as H  # noqa: E402

ROUNDS = 3


def low_priority() -> None:
    if sys.platform == "win32":
        import ctypes

        kernel32 = ctypes.windll.kernel32
        kernel32.GetCurrentProcess.restype = ctypes.c_void_p
        kernel32.SetPriorityClass.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), 0x4000)  # below normal


def miner_id(n: int, salt: int = 0) -> bytes:
    """`salt` picks another set of miners, to see how much a result moves by chance (amendment 1)."""
    extra = salt.to_bytes(4, "little") if salt else b""
    return H.h.tagged_hash(H.UNIT_TAG, b"simulated miner", n.to_bytes(8, "little"), extra)


def dump_model(model: H.Model) -> dict:
    return {"hidden": model.hidden, "weights": list(model.weights)}


def load_model(d: dict) -> H.Model:
    return H.Model(d["hidden"], tuple(d["weights"]))


def new_state() -> dict:
    return {"round": 0, "miner": 0, "rounds": [], "strikes": 0, "units": 0, "refused": 0, "miner_cpu": 0.0,
            "hub_cpu": 0.0, "up_bytes": 0, "down_bytes": 0, "scored": 0, "recomputed": 0}


def save(path: Path, state: dict) -> None:
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(state))
    tmp.replace(path)


def run_task(data: H.Data, path: Path, miners: int, deadline: float, salt: int = 0) -> bool:
    """Returns True when the task is done."""
    state = json.loads(path.read_text()) if path.exists() else new_state()
    if state["round"] >= ROUNDS:
        return True
    hub = H.Hub()
    hub.add(data)
    task = hub.tasks[data.table_id]
    if "champion" in state:
        task.champion, task.error = load_model(state["champion"]), int(state["error"])
        task.head, task.version, task.stale_rounds = bytes.fromhex(state["head"]), state["version"], state["stale"]
        if state.get("best"):
            b = state["best"]
            task.best = H.Submission(data.table_id, bytes.fromhex(b["champion_hash"]), bytes.fromhex(b["miner"]),
                                     b["unit_no"], bytes.fromhex(b["root"]), b["best"], load_model(b["model"]),
                                     int(b["error"]))

    def store() -> None:
        b = task.best
        state.update(champion=dump_model(task.champion), error=str(task.error), head=task.head.hex(),
                     version=task.version, stale=task.stale_rounds,
                     best=None if b is None else {"champion_hash": b.champion_hash.hex(), "miner": b.miner.hex(),
                                                  "unit_no": b.unit_no, "root": b.root.hex(), "best": b.best,
                                                  "model": dump_model(b.model), "error": str(b.error)})
        save(path, state)

    while state["round"] < ROUNDS:
        r = state["round"]
        beacon = H.h.tagged_hash(H.CHALLENGE_TAG, b"beacon", data.table_id.to_bytes(4, "little"), bytes([r]))
        while state["miner"] < miners:
            if time.monotonic() > deadline:
                store()
                return False
            champion = task.champion
            t0 = time.process_time()
            work = H.mine(data, champion, miner_id(state["miner"], salt), r)
            t1 = time.process_time()
            before = hub.recomputed, hub.scored
            opened: list[int] = []

            def opening(j: int, work: H.Work = work, opened: list[int] = opened):
                out = work.open(j)
                opened.append(4 + 32 + 16 + 33 * len(out[2]))
                return out

            verdict = hub.submit(work.submission, beacon, opening)
            state["hub_cpu"] += time.process_time() - t1
            state["miner_cpu"] += t1 - t0
            state["units"] += 1
            state["refused"] += verdict != "ok"
            state["recomputed"] += hub.recomputed - before[0]
            state["scored"] += hub.scored - before[1]
            state["up_bytes"] += work.submission.size() + sum(opened)
            state["down_bytes"] += 4 * len(champion.weights) + 36
            state["miner"] += 1
        hub.close_round(data.table_id)
        state["rounds"].append({
            "round": r + 1,
            "selection_skill": H.skill(data, task.champion, data.selection),
            "test_skill": H.skill(data, task.champion, data.test),
            "hidden": task.champion.hidden,
            "version": task.version,
            "candidates": (r + 1) * miners * H.CANDIDATES,
        })
        state["round"], state["miner"] = r + 1, 0
        store()
    return True


def report(out: Path) -> None:
    rows: dict[tuple[int, int], dict] = {}
    for path in sorted(out.glob("t*-n*.json")):
        table, n = (int(x[1:]) for x in path.stem.split("-"))
        rows[(table, n)] = json.loads(path.read_text())
    print("task | miners | rounds | test skill | selection skill | optimism | hidden | miner CPU s | hub CPU s | hub/miner | "
          "bytes up per unit")
    for (table, n), s in sorted(rows.items()):
        if not s["rounds"]:
            continue
        last = s["rounds"][-1]
        ratio = s["hub_cpu"] / s["miner_cpu"] if s["miner_cpu"] else 0.0
        print(f"{table} | {n} | {last['round']} | {last['test_skill']:+.4f} | {last['selection_skill']:+.4f} | "
              f"{last['selection_skill'] - last['test_skill']:+.4f} | {last['hidden']} | {s['miner_cpu']:.1f} | "
              f"{s['hub_cpu']:.2f} | {ratio:.1%} | {s['up_bytes'] // s['units']}")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--miners", type=int, default=1)
    parser.add_argument("--tasks", default=",".join(str(t) for t in H.TASKS))
    parser.add_argument("--seconds", type=float, default=100.0)
    parser.add_argument("--salt", type=int, default=0)
    parser.add_argument("--steps", type=int, default=H.STEPS, help="steps per candidate (32: first design)")
    parser.add_argument("--report", action="store_true")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    if args.report:
        report(args.out)
        return
    low_priority()
    H.STEPS = args.steps  # one value per output directory
    deadline = time.monotonic() + args.seconds
    for table_id in (int(t) for t in args.tasks.split(",")):
        path = args.out / f"t{table_id}-n{args.miners}.json"
        if path.exists() and json.loads(path.read_text()).get("round", 0) >= ROUNDS:
            continue
        if time.monotonic() > deadline or not run_task(
                H.Data(args.data / f"{table_id}.rds"), path, args.miners, deadline, args.salt):
            print(f"stopped at table {table_id}; run again to continue")
            return
        print(f"table {table_id} done with {args.miners} miners")
    print("all done")


if __name__ == "__main__":
    main()
