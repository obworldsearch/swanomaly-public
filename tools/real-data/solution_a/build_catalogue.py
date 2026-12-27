"""Builds 8006.rds (T, N) and 9004.rds (F0..F4, N-F0..N-F4) from the files of fetch.py. Standard library only.
    python -I build_catalogue.py <download folder> <new out folder>"""
import csv, io, json, math, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from build_datasets import write_rds1  # noqa: E402
from build_tess_toi import LOG_COLUMNS, FEATURES, permuted  # noqa: E402
from build_kepler_koi import K10, features, koi_number  # noqa: E402
from build_kepler_koi_v2 import FOLDS, hash_fold_parts  # noqa: E402

LABEL = {"CP": 1, "KP": 1, "FP": 0, "FA": 0}


def norm(s):
    return " ".join(s.split()).lower()


def read_csv(path):
    """Rows with normalised column names; '#' comment lines and MAST's line of types are dropped."""
    lines = [l for l in Path(path).read_text(encoding="utf-8-sig").splitlines() if l.strip() and not l.startswith("#")]
    rows = [{norm(k): (v or "").strip() for k, v in r.items() if k} for r in csv.DictReader(io.StringIO("\n".join(lines)))]
    if rows and all(v in ("", "string", "integer", "float", "ra", "dec", "datetime") for v in rows[0].values()):
        rows = rows[1:]
    return rows


def pick(row, *names):
    for n in names:
        if n in row:
            return row[n]
    raise SystemExit(f"column {names[0]!r} not found; the file has {sorted(row)}")


def number(v):
    try:
        x = float(v)
    except (TypeError, ValueError):
        return None
    return x if math.isfinite(x) else None


def toi_rows(folder):
    """One dict per labelled TOI: tic, toi, label and the values of the catalogue."""
    out = []
    for r in read_csv(Path(folder) / "toi-prime.csv"):
        disp = pick(r, "exofop disposition").upper()
        if disp in LABEL:
            out.append({"tic": int(pick(r, "tic")), "toi": float(pick(r, "full toi id")), "label": LABEL[disp],
                        "period": number(pick(r, "orbital period value", "orbital period (days) value")),
                        "duration": number(pick(r, "transit duration value", "transit duration (hours) value")),
                        "depth": number(pick(r, "transit depth value", "transit depth (ppm) value")),
                        "tmag": number(pick(r, "tmag value", "tmag"))})
    return sorted(out, key=lambda x: x["toi"])


def toi_features(t, s):
    """The ten values of build_tess_toi.FEATURES (protocol), or None."""
    p, dur, depth, tmag = t["period"], t["duration"], t["depth"], t["tmag"]
    teff, rad, mass, dist = (number(s.get(k)) for k in ("Teff", "rad", "mass", "d"))
    if any(v is None or v <= 0 for v in (p, dur, depth, teff, rad, mass, dist)) or tmag is None:
        return None
    a = (mass * (p / 365.25) ** 2) ** (1 / 3)
    insol = rad ** 2 * (teff / 5772) ** 4 / a ** 2
    raw = {"pl_orbper": p, "pl_trandurh": dur, "pl_trandep": depth, "pl_rade": 109.076 * rad * math.sqrt(depth * 1e-6),
           "pl_eqt": 278.5 * insol ** 0.25, "pl_insol": insol, "st_teff": teff, "st_rad": rad, "st_tmag": tmag, "st_dist": dist}
    return [math.log10(raw[k]) if k in LOG_COLUMNS else raw[k] for k in FEATURES]


def emit(out, name, table, train, held, nfeat, null=False):
    if null:
        train = [(f, l) for (f, _), l in zip(train, permuted([l for _, l in train]))]
    (out / name).mkdir(parents=True, exist_ok=True)
    write_rds1(out / name / f"{table}.rds", table, nfeat, train, held)
    print(f"{name}/{table}.rds train {len(train)} (positive {sum(l for _, l in train) / len(train):.3f}) "
          f"held-out {len(held)} (positive {sum(l for _, l in held) / len(held):.3f})")


def build_8006(folder, out):
    stars = {int(r["ID"]): r for r in json.loads((Path(folder) / "tic.json").read_text())}
    rows = toi_rows(folder)
    depths = sorted(t["depth"] for t in rows if t["depth"])
    if depths[len(depths) // 2] < 1:
        raise SystemExit("transit depth does not look like ppm; the protocol says ppm: stop")
    recs = []
    for t in rows:
        f = toi_features(t, stars.get(t["tic"], {}))
        if f is not None:
            recs.append((int(t["toi"]), t["toi"], f, t["label"]))
    ids = sorted({r[0] for r in recs})
    train_set = set(ids[:int(0.75 * len(ids))])
    train = [(f, l) for s, _, f, l in recs if s in train_set]
    held = [(f, l) for s, _, f, l in recs if s not in train_set]
    print(f"8006: labelled {len(rows)}, complete {len(recs)}")
    emit(out, "T", 8006, train, held, len(FEATURES))
    emit(out, "N", 8006, train, held, len(FEATURES), null=True)


# the MAST search page heads its CSV with display names, not the koi_ identifiers
MAST_HEADINGS = {"koi_period": "period", "koi_duration": "duration", "koi_depth": "transit depth", "koi_prad": "planet radius",
                 "koi_teq": "teq", "koi_insol": "insolation flux", "koi_steff": "teff", "koi_slogg": "log(g)",
                 "koi_srad": "stellar radius", "koi_kepmag": "kepmag"}


def build_9004(folder, out):
    recs, lost = [], 0
    for r in read_csv(Path(folder) / "koi-mast.csv"):
        row = {col: pick(r, col, MAST_HEADINGS[col]) for col, _ in K10}
        disp = pick(r, "koi_disposition", "nexsci disposition").upper()
        if disp not in ("CONFIRMED", "FALSE POSITIVE"):
            continue
        f = features(row, K10)
        if f is None:
            lost += 1
            continue
        recs.append((int(float(pick(r, "kepid", "kepler id"))), koi_number(pick(r, "kepoi_name", "koi name")), f, int(disp == "CONFIRMED")))
    print(f"9004: kept {len(recs)}, dropped for a missing feature {lost}")
    for j in range(FOLDS):
        train, held = hash_fold_parts(recs, j)
        emit(out, f"F{j}", 9004, train, held, len(K10))
        emit(out, f"N-F{j}", 9004, train, held, len(K10), null=True)


def main():
    folder, out = Path(sys.argv[1]), Path(sys.argv[2])
    build_8006(folder, out)
    build_9004(folder, out)


if __name__ == "__main__":
    main()
