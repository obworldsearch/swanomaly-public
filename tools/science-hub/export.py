"""From a hub's ledger to what the Discovery Engine and the interfaces read: one JSON file, rebuilt and re-checked.

    python -I tools/science-hub/export.py <ledger> <data dir> <out.json> [--participants simulated|unverified]

The ledger's chain is verified and every champion is recomputed on a CPU before anything is written. Format
`swanomaly-science/1`, documented in `tools/science-hub/README.md`.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import backends as B  # noqa: E402
import datasets as D  # noqa: E402
import science as S  # noqa: E402

SCHEMA = "swanomaly-science/1"
NOTES = [
    "Off consensus: no block, reward or node depends on these values.",
    "Scores are Brier skill against the constant training rate of positives: 0 is no better than that constant.",
    "Selection records decide which model is kept; test records decide nothing. Both come from public files.",
    "A score is not a discovery and not a probability that an event will happen.",
]


def build(events: list[dict], data_dir: Path, backend, participants: str) -> dict:
    manifest = json.loads((data_dir / "manifest.json").read_text())
    names = [e["task"] for e in events if e["type"] == "task"]
    selection = {n: D.load(data_dir, n) for n in names}
    test = {n: D.load(data_dir, n, "test") for n in names}
    reproduced = S.replay(events, selection, backend)

    def scores(name: str, model: S.Model) -> dict:
        return {"selection_skill": round(S.skill(backend, selection[name], model), 6),
                "test_skill": round(S.skill(backend, test[name], model), 6)}

    tasks = {n: {"inputs": selection[n].dim, "data_sha256": selection[n].sha256, "source_pin": manifest[n]["source_pin"],
                 "records": {k: manifest[n][k] for k in ("train", "selection", "test")},
                 "units": 0, "candidates": 0, "history": [], "model": None} for n in names}
    miners: dict[str, dict] = {}
    units = {}
    for e in events:
        if e["type"] == "unit":
            units[e["seq"]] = e
            t = tasks[e["task"]]
            who = miners.setdefault(e["miner"], {"units": 0, "refused": 0, "candidates": 0, "champion_moves": 0})
            who["units"] += 1
            if e["verdict"] == "ok":
                t["units"] += 1
                t["candidates"] += e["count"]
                who["candidates"] += e["count"]
            else:
                who["refused"] += 1
        elif e["type"] == "champion":
            t = tasks[e["task"]]
            model = S.Model(e["hidden"], tuple(e["weights"]))
            miners[units[e["unit_seq"]]["miner"]]["champion_moves"] += 1
            point = {"version": e["version"], "ledger_seq": e["seq"], "miner": units[e["unit_seq"]]["miner"],
                     "candidates_so_far": t["candidates"], **scores(e["task"], model)}
            t["history"].append(point)
            t["model"] = {"version": e["version"], "hidden": e["hidden"], "weights": e["weights"], "id": e["model"],
                          **{k: point[k] for k in ("selection_skill", "test_skill")}}
    return {"schema": SCHEMA, "ledger_head": events[-1]["hash"] if events else None, "events": len(events),
            "champions_recomputed": reproduced["champions_recomputed"],
            "participants": {"kind": participants, "identities": len(miners)}, "tasks": tasks, "miners": miners,
            "notes": NOTES}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("ledger", type=Path)
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--archive", type=Path, action="append", default=[], help="where moved segments are")
    parser.add_argument("--participants", choices=("simulated", "unverified"), default="unverified",
                        help="identities of an open hub are not verified to be distinct machines")
    args = parser.parse_args()
    value = build(S.read_history(args.ledger, tuple(args.archive)), args.data, B.verifier(), args.participants)
    args.out.write_text(json.dumps(value, indent=1, sort_keys=True))
    print(f"{args.out}: {len(value['tasks'])} tasks, {value['champions_recomputed']} champions recomputed")


if __name__ == "__main__":
    main()
