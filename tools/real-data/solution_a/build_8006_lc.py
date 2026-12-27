"""8006 without TIC columns (solution-a-addendum-8006-no-tic-2026-12-26.md): period, duration, depth from toi-prime and seven of
our own light-curve measurements. In the swanomaly-discovery image:
    python build_8006_lc.py <discovery-model repo> <download folder> <new out folder>"""
import math, pickle, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
repo, folder, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
sys.path.insert(0, str(repo / "src"))
from sdisc import model  # noqa: E402
from build_catalogue import emit, toi_rows  # noqa: E402

MEASURED = model.PHYSICS[3:10]


def main():
    assert MEASURED == ["log_snr", "log_transits", "log_odd_even_sigma", "secondary_fraction", "secondary_significance",
                        "ingress_egress_asymmetry", "shape_centre_minus_edge"]
    tois = {}
    for t in toi_rows(folder):  # sorted by TOI: the lowest number of a star wins
        tois.setdefault(t["tic"], t)
    records = []
    for name in ("work/dev/pilot.pkl", "work/v2/test-all.pkl"):
        records += [r for r in pickle.load(open(repo / name, "rb")) if not r.get("left")]
    assert len({r["tic"] for r in records}) == len(records)
    recs, unlabelled, incomplete = [], 0, 0
    for r in records:
        t = tois.get(r["tic"])
        if t is None:
            unlabelled += 1
            continue
        cat = (t["period"], t["duration"], t["depth"])
        if any(v is None or v <= 0 for v in cat) or set(MEASURED) & set(r["missing"]):
            incomplete += 1
            continue
        f = [math.log10(v) for v in cat] + [float(v) for v in r["B"][3:10]]
        recs.append((int(t["toi"]), t["toi"], f, t["label"]))
    recs.sort(key=lambda x: x[1])
    ids = sorted({r[0] for r in recs})
    train_set = set(ids[:int(0.75 * len(ids))])
    train = [(f, l) for s, _, f, l in recs if s in train_set]
    held = [(f, l) for s, _, f, l in recs if s not in train_set]
    print(f"8006: measured records {len(records)}, no label {unlabelled}, incomplete {incomplete}, kept {len(recs)}")
    emit(out, "T", 8006, train, held, 10)
    emit(out, "N", 8006, train, held, 10, null=True)


if __name__ == "__main__":
    main()
