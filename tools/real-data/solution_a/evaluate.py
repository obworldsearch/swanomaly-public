"""Applies the pass lines of the protocol to the harness outputs. In the swanomaly-discovery image:
    python evaluate.py <discovery-model repo> <out folder>"""
import json, re, struct, sys
from pathlib import Path
import numpy as np

repo, out = Path(sys.argv[1]), Path(sys.argv[2])
sys.path.insert(0, str(repo / "src"))
from sdisc import model  # noqa: E402


def harness(name):
    return model.parse_harness((out / name / "harness.md").read_text())


def heldout_rate_low(name):
    m = re.search(r"Skill against the held-out base rate:.*?\*\*([+-][0-9.]+) \.\. ([+-][0-9.]+)\*\*", (out / name / "paired.md").read_text())
    return float(m[1])


def preds(name):
    b = (out / name / "preds.bin").read_bytes()
    assert b[:4] == b"PRD1"
    hist, n = struct.unpack_from("<II", b, 4)
    y = np.frombuffer(b, np.uint8, n, 20).astype(int)
    p = np.frombuffer(b, "<i4", hist * n, 20 + n).reshape(hist, n) / 65536
    return y, p


report = {}
if (out / "T").exists():
    t, n = harness("T"), harness("N")
    report["8006"] = {"T": t, "N": n, "PASS": t["verdict"] == "LEARNS" and n["verdict"] != "LEARNS"}
if (out / "F0").exists():
    folds = {}
    for j in range(5):
        h, null, low = harness(f"F{j}"), harness(f"N-F{j}"), heldout_rate_low(f"F{j}")
        ok = (h["verdict"] == "LEARNS" and h["skill_vs_heldout_rate"] > 0 and low > 0 and h["auc"] >= 0.75 and null["verdict"] != "LEARNS")
        folds[f"F{j}"] = {"verdict": h["verdict"], "skill": h["mean_skill"], "heldout_rate_interval_low": low, "auc": h["auc"],
                          "null": null["verdict"], "positive": ok}
    report["9004"] = {"folds": folds, "PASS": folds["F0"]["positive"] and sum(f["positive"] for f in folds.values()) >= 4}
if (out / "V2").exists():
    v, p, later = harness("V2"), harness("V2N"), harness("LATER")
    checks = np.array(json.loads((out / "facts-8010.json").read_text())["checks_failed"])
    y, outputs = preds("V2")
    assert len(y) == len(checks)
    ok = checks == 0
    table, difference = model.intervals({"classical": [(ok, -checks.astype(float))], "model": [(q > 0.5, q) for q in outputs],
                                         "classical + model": [((q > 0.5) & ok, q - (~ok)) for q in outputs]}, y)
    d = difference("classical + model", "classical")
    report["8010"] = {"V2": v, "V2N": p, "LATER": later, "contenders": table, "classical+model minus classical": d,
                      "criterion_1": v["verdict"] == "LEARNS" and p["verdict"] != "LEARNS" and p["mean_skill"] <= 0,
                      "criterion_2": d["interval95"][0] > 0}
    report["8010"]["PASS"] = report["8010"]["criterion_1"] and report["8010"]["criterion_2"]
(out / "criteria.json").write_text(json.dumps(report, indent=1, default=float))
for table, r in report.items():
    print(table, "PASS" if r["PASS"] else "FAIL", json.dumps({k: v for k, v in r.items() if k != "PASS"}, default=float)[:900])
