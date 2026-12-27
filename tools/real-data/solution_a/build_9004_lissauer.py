"""9004 from the machine-readable table of Lissauer et al. 2024 (solution-a-addendum-9004-lissauer-2026-12-26.md). In the swanomaly-discovery image or any Python 3:
    python -I build_9004_lissauer.py <table.txt> <columns.json> <new out folder>
columns.json gives the heading in the file of each key of KEYS, read from its byte-by-byte description."""
import json, math, re, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
from build_catalogue import emit  # noqa: E402
from build_kepler_koi import koi_number  # noqa: E402
from build_kepler_koi_v2 import FOLDS, hash_fold_parts  # noqa: E402

FEATURES = [("period", "log"), ("duration", "log"), ("depth", "log"), ("rp_rstar", "log"), ("impact", "raw"), ("snr", "log"),
            ("mes", "log"), ("transits", "log"), ("ttv", "raw"), ("kepmag", "raw")]
KEYS = ["kepid", "koi", "disposition", "kepler_name"] + [k for k, _ in FEATURES]


def read_mrt(path):
    """Rows {heading: text} of an AAS machine-readable table: the byte ranges of its description, the data after the last rule."""
    lines = Path(path).read_text(encoding="utf-8").splitlines()
    rules = [i for i, l in enumerate(lines) if l.startswith(("----------", "=========="))]
    start = next((i for i, l in enumerate(lines) if l.lower().startswith("byte-by-byte description")), None)
    if start is None:
        raise SystemExit("not a machine-readable table: no byte-by-byte description")
    after = [i for i in rules if i > start]
    cols = []
    for l in lines[after[1] + 1:after[2]]:  # rule, header line, rule, the columns, rule
        m = re.match(r"\s*(?:(\d+)\s*-\s*)?(\d+)\s+[AIFE][\d.]+\s+\S+\s+(\S+)", l)
        if m:
            cols.append((m[3], int(m[1] or m[2]) - 1, int(m[2])))
    return [{name: l[a:b].strip() for name, a, b in cols} for l in lines[rules[-1] + 1:] if l.strip()], [c[0] for c in cols]


def value(text, key, kind):
    try:
        v = float(text)
    except ValueError:
        return None
    if not math.isfinite(v) or v < 0 or (v == 0 and key not in ("impact", "ttv", "kepmag")):
        return None
    return math.log10(v) if kind == "log" else v


def main():
    table, mapping, out = Path(sys.argv[1]), json.loads(Path(sys.argv[2]).read_text()), Path(sys.argv[3])
    rows, headings = read_mrt(table)
    absent = [k for k in KEYS if mapping.get(k) not in headings]
    if absent:
        raise SystemExit(f"columns.json: no valid heading for {absent}; the file has {headings}")
    recs, lost, others = [], 0, 0
    for r in rows:
        disp, named = r[mapping["disposition"]][:1].upper(), r[mapping["kepler_name"]] not in ("", "---")
        if not (disp == "F" or (disp == "P" and named)):
            others += 1
            continue
        flag = r[mapping["ttv"]]
        assert flag[:1] in ("t", "T") and flag[1:2] in ("0", "1"), f"TTV flag {flag!r}"
        f = [value(flag[1] if k == "ttv" else r[mapping[k]], k, kind) for k, kind in FEATURES]
        if any(v is None for v in f):
            lost += 1
            continue
        recs.append((int(r[mapping["kepid"]]), koi_number(r[mapping["koi"]]), f, int(disp == "P")))
    print(f"9004: rows {len(rows)}, not labelled {others}, dropped for a missing feature {lost}, kept {len(recs)}")
    for j in range(FOLDS):
        train, held = hash_fold_parts(recs, j)
        emit(out, f"F{j}", 9004, train, held, len(FEATURES))
        emit(out, f"N-F{j}", 9004, train, held, len(FEATURES), null=True)


if __name__ == "__main__":
    main()
