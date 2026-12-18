"""Build the TESS TOI real-data files T and N of docs/analysis/tess-toi-real-data-protocol-2026-12-15.md.

Standard library only. Run in the dev image with no network:
  tools/model-vs-real/pyrun.sh tools/real-data/build_tess_toi.py /data/TESS-TOI/toi.csv /work/.work/tess/out
Writes <out>/T/8006.rds and <out>/N/8006.rds (format RDS1; table id 8006 = SPA-06, host chosen by the founder, ADR 0155)
and prints the counts, base rates and SHA-256 of the source and of both files.
"""
import csv
import hashlib
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_datasets import write_rds1  # noqa: E402

PLACEHOLDER_TABLE_ID = 8006
LOG_COLUMNS = ["pl_orbper", "pl_trandurh", "pl_trandep", "pl_rade", "pl_insol", "st_dist"]
RAW_COLUMNS = ["pl_eqt", "st_teff", "st_rad", "st_tmag"]
FEATURES = ["pl_orbper", "pl_trandurh", "pl_trandep", "pl_rade", "pl_eqt", "pl_insol", "st_teff", "st_rad", "st_tmag", "st_dist"]
M64 = (1 << 64) - 1


def splitmix64(state):
    state = (state + 0x9E3779B97F4A7C15) & M64
    z = state
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M64
    return state, z ^ (z >> 31)


def permuted(labels, seed=1):
    out, state = list(labels), seed
    for i in range(len(out) - 1, 0, -1):
        state, r = splitmix64(state)
        j = r % (i + 1)
        out[i], out[j] = out[j], out[i]
    return out


def feature_row(r):
    vals = []
    for k in FEATURES:
        try:
            v = float(r[k])
        except (ValueError, TypeError):
            return None
        if k in LOG_COLUMNS:
            if v <= 0:
                return None
            v = math.log10(v)
        vals.append(v)
    return vals


def main():
    src, out = Path(sys.argv[1]), Path(sys.argv[2])
    print("source", src.name, hashlib.sha256(src.read_bytes()).hexdigest())
    rows = list(csv.DictReader(open(src, encoding="utf-8")))
    recs = []
    for r in rows:
        disp = r["tfopwg_disp"]
        if disp not in ("CP", "KP", "FP", "FA"):
            continue
        f = feature_row(r)
        if f is None:
            continue
        recs.append((int(float(r["toi"])), float(r["toi"]), f, 1 if disp in ("CP", "KP") else 0))
    recs.sort(key=lambda x: x[1])
    stars = sorted({s for s, _, _, _ in recs})
    n_train_stars = int(0.75 * len(stars))
    train_set = set(stars[:n_train_stars])
    train = [(f, l) for s, _, f, l in recs if s in train_set]
    held = [(f, l) for s, _, f, l in recs if s not in train_set]
    print(f"resolved complete records {len(recs)}; stars {len(stars)}; training stars {n_train_stars} (TOI up to {stars[n_train_stars - 1]}), held-out stars {len(stars) - n_train_stars} (TOI from {stars[n_train_stars]})")
    print(f"train {len(train)} positive {sum(l for _, l in train) / len(train):.3f}; held-out {len(held)} positive {sum(l for _, l in held) / len(held):.3f}")
    (out / "T").mkdir(parents=True, exist_ok=True)
    (out / "N").mkdir(parents=True, exist_ok=True)
    write_rds1(out / "T" / f"{PLACEHOLDER_TABLE_ID}.rds", PLACEHOLDER_TABLE_ID, len(FEATURES), train, held)
    shuffled = permuted([l for _, l in train])
    write_rds1(out / "N" / f"{PLACEHOLDER_TABLE_ID}.rds", PLACEHOLDER_TABLE_ID, len(FEATURES), [(f, l) for (f, _), l in zip(train, shuffled)], held)


if __name__ == "__main__":
    main()
