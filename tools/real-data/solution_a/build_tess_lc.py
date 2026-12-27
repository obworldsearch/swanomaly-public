"""8010: the records of model v2 (already measured from CC0 light curves), relabelled from toi-prime. No catalogue value of the
NASA Exoplanet Archive enters: only the TOI number (order), the TIC and the label. In the swanomaly-discovery image:
    python build_tess_lc.py <discovery-model repo> <download folder> <new out folder>"""
import json, pickle, sys
from pathlib import Path
import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
repo, folder, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
sys.path.insert(0, str(repo / "src"))
from sdisc import features2, model  # noqa: E402
from build_catalogue import toi_rows  # noqa: E402


def relabel(records, labels):
    got = [{**r, **labels[r["tic"]]} for r in records if r["tic"] in labels and not r.get("left")]
    return sorted(got, key=lambda r: r["toi"])


def main():
    labels = {}
    for t in toi_rows(folder):  # sorted by TOI: the lowest number of a star wins
        labels.setdefault(t["tic"], {"label": t["label"], "toi": t["toi"]})
    pilot = relabel(pickle.load(open(repo / "work/dev/pilot.pkl", "rb")), labels)
    test = relabel(pickle.load(open(repo / "work/v2/test-all.pkl", "rb")), labels)
    assert not {r["tic"] for r in pilot} & {r["tic"] for r in test}
    out.mkdir(parents=True, exist_ok=True)
    cut = len(pilot) * 955 // 1274
    later = [r for r in test if r["toi"] >= pilot[cut]["toi"]]
    sha = {}
    for name, train, held, null in (("V2", pilot, test, False), ("V2N", pilot, test, True), ("LATER", pilot[:cut], later, False)):
        both = train + held
        y = [r["label"] for r in both]
        if null:
            y = model.permuted(y[:len(train)]) + y[len(train):]
        x, _ = features2.encode(both, "depth", np.arange(len(train)), "scalars", 4.0)
        sha[name] = model.write_file(out / name / "8010.rds", x, y, len(train))
    facts = {"checks_failed": [r["checks_failed"] for r in test], "labels": [r["label"] for r in test], "files": sha}
    (out / "facts-8010.json").write_text(json.dumps(facts))
    print(json.dumps(sha, indent=1), "later records", len(later))


if __name__ == "__main__":
    main()
