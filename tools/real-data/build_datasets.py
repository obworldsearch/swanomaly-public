"""Build the committed real-data files of ADR 0146 (format RDS1) from public sources.

Standard library only. Run it with `python -I tools/real-data/build_datasets.py <name> <data-dir> <out-dir>`
where <name> is swx01, atm04, phy12, atm03, spa02, fin01 or oce01 (oce01 also needs numpy and h5py, run from the unpacked wheels inside the
container with no network). It reads files that were downloaded earlier (see
docs/analysis/real-data-inventory-2026-12-05.md), never fetches anything, and writes one file per table
plus a line for docs/analysis/real-data-datasets-2026-12-14.md.

File format RDS1 (little endian, integers only):
  magic   4 bytes  "RDS1"
  table   u32      table id
  nfeat   u16      features per record
  pad     u16      0
  ntrain  u32      records of the training part
  nheld   u32      records of the held-out part (never drawn by a training step)
  records ntrain then nheld: nfeat x i32 (Q16.16) then u8 label (0 or 1)
The split is fixed here by time, never at random. Features are standardised before they are written: each feature
has the mean and the (population) standard deviation of the TRAINING part removed, and the result is clamped to
-8..8, the input range of the integer model, then rounded to Q16.16. The held-out part uses the training statistics.
"""

import hashlib
import math
import struct
import sys
from pathlib import Path

Q = 65536


def q16(x):
    return int(round(x * Q))


def write_rds1(path, table_id, nfeat, train, held):
    cols = list(zip(*[f for f, _ in train]))
    stats = []
    for c in cols:
        mean = sum(c) / len(c)
        sd = math.sqrt(sum((v - mean) ** 2 for v in c) / len(c)) or 1.0
        stats.append((mean, sd))

    def z(feats):
        return [max(-8.0, min(8.0, (v - m) / sd)) for v, (m, sd) in zip(feats, stats)]

    out = bytearray(b"RDS1")
    out += struct.pack("<IHHII", table_id, nfeat, 0, len(train), len(held))
    for feats, label in train + held:
        assert len(feats) == nfeat and label in (0, 1)
        out += struct.pack("<" + "i" * nfeat, *[q16(v) for v in z(feats)]) + struct.pack("<B", label)
    Path(path).write_bytes(bytes(out))
    digest = hashlib.sha256(out).hexdigest()
    pos = sum(l for _, l in train)
    posh = sum(l for _, l in held)
    print(f"{Path(path).name} table={table_id} features={nfeat} train={len(train)} (positive {pos}) "
          f"held-out={len(held)} (positive {posh}) bytes={len(out)} sha256={digest}")
    print("  train mean/sd: " + ", ".join(f"{m:.6g}/{sd:.6g}" for m, sd in stats))


# ---------------------------------------------------------------- SWX-01
# Features: means over the previous 6 hours of NASA OMNI hourly solar-wind words 9 (|B|), 17 (Bz GSM),
# 24 (proton density), 25 (flow speed), 29 (flow pressure); at least 4 of the 6 hours valid.
# Words 39 (Kp), 40 (sunspot number), 41 (Dst), 42 (AE) are never read: 40 is CC BY-NC data and 41, 42 are
# Kyoto data (non-commercial). Label: the GFZ Kp (CC BY 4.0) reaches 5 in the next 24 hours.
# One record every 3 hours, aligned with the Kp intervals. Training part up to 2015, held-out 2016 to 2025.
OMNI_WORDS = [(9, 999.9), (17, 999.9), (24, 999.9), (25, 9999.0), (29, 99.99)]


def build_swx01(data, out):
    omni = {}
    with open(data / "SWX-01" / "omni2_all_years.dat", encoding="ascii") as f:
        for line in f:
            t = line.split()
            if len(t) < 49:
                continue
            year, doy, hour = int(t[0]), int(t[1]), int(t[2])
            vals = []
            for w, fill in OMNI_WORDS:
                v = float(t[w - 1])
                vals.append(None if abs(v - fill) < 1e-6 or v >= fill else v)
            omni[(year, doy, hour)] = vals
    kp = {}
    with open(data / "SWX-01" / "gfz-Kp_ap_since_1932.txt", encoding="ascii") as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            t = line.split()
            year, month, day, hh = int(t[0]), int(t[1]), int(t[2]), float(t[3])
            kp[(year, month, day, int(hh))] = float(t[7])
    import datetime as dt

    def doy(y, m, d):
        return dt.date(y, m, d).timetuple().tm_yday

    train, held = [], []
    keys = sorted(k for k in kp if 1981 <= k[0] <= 2025)
    kp_by_ord = {}
    for (y, m, d, h), v in kp.items():
        kp_by_ord[dt.datetime(y, m, d, h)] = v
    for (y, m, d, h) in keys:
        start = dt.datetime(y, m, d, h)
        feats = []
        ok = True
        for wi in range(len(OMNI_WORDS)):
            vs = []
            for back in range(1, 7):
                s = start - dt.timedelta(hours=back)
                v = omni.get((s.year, s.timetuple().tm_yday, s.hour))
                if v is not None and v[wi] is not None:
                    vs.append(v[wi])
            if len(vs) < 4:
                ok = False
                break
            feats.append(sum(vs) / len(vs))
        if not ok:
            continue
        future = [kp_by_ord.get(start + dt.timedelta(hours=3 * i)) for i in range(8)]
        if any(v is None for v in future):
            continue
        label = 1 if max(future) >= 5.0 else 0
        (train if y <= 2015 else held).append((feats, label))
    write_rds1(out / "swx01-real-v1.rds", 9001, 5, train, held)


# ---------------------------------------------------------------- ATM-04
# NOAA NHC HURDAT2 (Atlantic and north-east/north-central Pacific), synoptic fixes (00, 06, 12, 18 UTC) of
# storms at tropical-storm strength (34 kt) or more, with a minimum pressure and a fix exactly 24 h earlier and
# 24 h later in the same storm. Features: max wind (kt), wind change over the previous 24 h (kt), latitude,
# longitude (degrees east, negative west), minimum pressure (mb). Label: wind rises by 30 kt or more within the
# next 24 h (rapid intensification). Training part up to 2009, held-out 2010 to 2025.
def parse_hurdat(path):
    storms = []
    cur = None
    for line in open(path, encoding="ascii"):
        p = [x.strip() for x in line.split(",")]
        if len(p) >= 3 and len(p[0]) == 8 and p[0][:2] in ("AL", "EP", "CP"):
            cur = []
            storms.append((p[0], cur))
        elif cur is not None and len(p) >= 8:
            hhmm = p[1]
            if hhmm not in ("0000", "0600", "1200", "1800"):
                continue
            lat = float(p[4][:-1]) * (1 if p[4][-1] == "N" else -1)
            lon = float(p[5][:-1]) * (1 if p[5][-1] == "E" else -1)
            cur.append((int(p[0][:4]), p[0] + hhmm, lat, lon, int(p[6]), int(p[7])))
    return storms


def build_atm04(data, out):
    train, held = [], []
    for name in ("hurdat2-atlantic-1851-2025.txt", "hurdat2-nepac-1949-2025.txt"):
        for _sid, fixes in parse_hurdat(data / "ATM-04" / name):
            for i in range(4, len(fixes) - 4):
                y, _, lat, lon, wind, pres = fixes[i]
                prev, nxt = fixes[i - 4], fixes[i + 4]
                if wind < 34 or pres <= 0 or prev[4] < 0 or nxt[4] < 0:
                    continue
                # the fixes are 6 h apart only if the storm has no gap: check the stamps are consecutive days
                if not (_same_gap(prev[1], fixes[i][1]) and _same_gap(fixes[i][1], nxt[1])):
                    continue
                label = 1 if nxt[4] - wind >= 30 else 0
                (train if y <= 2009 else held).append(([wind, wind - prev[4], lat, lon, pres], label))
    write_rds1(out / "atm04-real-v1.rds", 1004, 5, train, held)


def _same_gap(a, b):
    import datetime as dt

    fa = dt.datetime.strptime(a[-12:], "%Y%m%d%H%M")
    fb = dt.datetime.strptime(b[-12:], "%Y%m%d%H%M")
    return fb - fa == dt.timedelta(hours=24)


# ---------------------------------------------------------------- PHY-12
# CMS open data record 301 (CC0-1.0), 2,000 dimuon events. Features: pt, eta, phi of both muons. Label: the
# dimuon mass lies in the J/psi window 3.0 to 3.2 GeV. Training part: the first 1,500 events of the file,
# held-out part: the last 500.
def build_phy12(data, out):  # superseded by tools/real-data/build_phy12_v3.py (ADR 0154); the pin of the 2010 file is gone
    import csv

    rows = list(csv.DictReader(open(data / "_new" / "cms301" / "dimuon-Jpsi.csv", encoding="ascii")))
    recs = []
    for r in rows:
        f = [float(r[k]) for k in ("pt1", "eta1", "phi1", "pt2", "eta2", "phi2")]
        m = float(r["M"])
        recs.append((f, 1 if 3.0 <= m <= 3.2 else 0))
    write_rds1(out / "phy12-real-v1.rds", 23012, 6, recs[:1500], recs[1500:])


# ---------------------------------------------------------------- OCE-01
# FOWD-CDIP wave files (University of Copenhagen ERDA; free for public use, cite the paper and acknowledge CDIP;
# the founder accepted the rounding to integers on 2026-12-14). A record is one wave. Label: the wave height is at least
# twice the significant wave height of its 30-minute sea state (the usual rogue-wave definition). Features: that sea
# state's significant wave height (direct), mean period (direct), skewness, kurtosis, steepness, bandwidth peakedness,
# bandwidth narrowness and Benjamin-Feir index (peakedness). The maximum-wave-height fields are not read. The 30-minute
# sea state contains the wave itself, so its statistics are slightly informed by it.
# Sampling: every rogue wave is kept, and one non-rogue wave in 200 (picked by wave number and station index, no
# randomness), so the positive rate of the file is about 4 %, not the 0.02 % of the sea. Files: every fourth file of the
# sorted list, even positions for training and odd positions for held-out, so no buoy is in both parts.
OCE_VARS = ["significant_wave_height_direct", "mean_period_direct", "skewness", "kurtosis", "steepness",
            "bandwidth_peakedness", "bandwidth_narrowness", "benjamin_feir_index_peakedness"]


def build_oce01(data, out):
    import glob

    import h5py
    import numpy as np

    files = sorted(glob.glob(str(data / "OCE-01" / "fowd" / "*.nc")))[::4]
    train, held = [], []
    for k, path in enumerate(files):
        with h5py.File(path, "r") as h:
            height = h["wave_height"][0].astype(np.float64)
            cols = [h["sea_state_30m_" + v][0].astype(np.float64) for v in OCE_VARS]
        hs = cols[0]
        ok = np.isfinite(height) & np.isfinite(hs) & (hs > 0.05)
        for c in cols:
            ok &= np.isfinite(c)
        idx = np.nonzero(ok)[0]
        rogue = height[idx] >= 2.0 * hs[idx]
        keep = rogue | (((idx.astype(np.uint64) * np.uint64(2654435761) + np.uint64(k * 7919)) % np.uint64(200)) == 0)
        sel = idx[keep]
        label = rogue[keep]
        part = train if k % 2 == 0 else held
        for j, lab in zip(sel, label):
            part.append(([float(c[j]) for c in cols], 1 if lab else 0))
        print(f"  {Path(path).name}: waves {len(idx)} kept {len(sel)} rogue {int(label.sum())}", file=sys.stderr)
    write_rds1(out / "oce01-real-v1.rds", 4001, len(OCE_VARS), train, held)


# ---------------------------------------------------------------- ATM-03
# NOAA NCEI GHCN-Daily (public domain US government data), element PRCP (tenths of mm), read from the all-stations tar in
# one streaming pass. Stations: United States stations (id starting "US") whose PRCP record covers 1950 to 2025 in the
# inventory, every 25th of the sorted list. A record is one station-day with the 30 previous days present and not
# quality-flagged. Features: rain on the day, the day before, two days before (mm), the 30-day sum (mm), sine and cosine of
# the day of the year, latitude. Label: the next day has at least 25.4 mm (one inch). One record in 40 is kept (by a hash
# of station and date, no randomness), so the base rate is the natural one. Training part up to 2009, held-out 2010 to 2025.
def build_atm03(data, out):
    import datetime as dt
    import tarfile
    import zlib

    cover = {}
    for line in open(data / "ATM-03" / "ghcnd-inventory.txt", encoding="ascii"):
        if line[31:35] == "PRCP" and line.startswith("US"):
            cover[line[:11]] = (int(line[36:40]), int(line[41:45]), float(line[12:20]))
    chosen = [i for i in sorted(cover) if cover[i][0] <= 1950 and cover[i][1] >= 2025][::25]
    want = {i + ".dly" for i in chosen}
    train, held = [], []
    nst = 0
    with tarfile.open(data / "ATM-03" / "ghcnd_all.tar.gz", "r|gz") as tar:
        for m in tar:
            base = m.name.split("/")[-1]
            if base not in want:
                continue
            sid = base[:-4]
            lat = cover[sid][2]
            rain = {}
            for line in tar.extractfile(m).read().decode("ascii").splitlines():
                if line[17:21] != "PRCP":
                    continue
                y, mo = int(line[11:15]), int(line[15:17])
                for d in range(31):
                    v = int(line[21 + 8 * d:26 + 8 * d])
                    q = line[27 + 8 * d]
                    if v == -9999 or q != " ":
                        continue
                    try:
                        rain[dt.date(y, mo, d + 1)] = v / 10.0
                    except ValueError:
                        pass
            nst += 1
            sidh = zlib.crc32(sid.encode())
            for day in sorted(rain):
                if day.year < 1951 or (zlib.crc32(day.isoformat().encode(), sidh) % 40) != 0:
                    continue
                nxt = rain.get(day + dt.timedelta(days=1))
                prev = [rain.get(day - dt.timedelta(days=k)) for k in range(0, 31)]
                if nxt is None or any(v is None for v in prev):
                    continue
                ang = 2 * math.pi * day.timetuple().tm_yday / 365.25
                feats = [prev[0], prev[1], prev[2], sum(prev[1:31]), math.sin(ang), math.cos(ang), lat]
                (train if day.year <= 2009 else held).append((feats, 1 if nxt >= 25.4 else 0))
    print(f"  stations read: {nst} of {len(chosen)} chosen", file=sys.stderr)
    write_rds1(out / "atm03-real-v1.rds", 1003, 7, train, held)


# ---------------------------------------------------------------- SPA-02
# GCAT general catalogue of artificial space objects (J. McDowell; CC BY 4.0, attribution). A record is one catalogued
# object in low Earth orbit (perigee 100 km or more, apogee 2,000 km or less, Primary Earth) with a known initial orbit.
# Features: perigee (km), apogee (km), inclination (degrees) of the catalogue's initial orbit. Label: the object decayed
# within two years of the orbit date (the catalogue's decay date). Objects still in orbit whose orbit date is less than two
# years before the catalogue date are left out, since their label is not known. Training part: orbit date up to 2009,
# held-out: 2010 onward.
def build_spa02(data, out):
    import datetime as dt

    months = {m: i + 1 for i, m in enumerate("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split())}

    def parse(text):
        t = text.replace("?", "").split()
        if len(t) < 3 or t[1] not in months:
            return None
        try:
            return dt.date(int(t[0]), months[t[1]], int(t[2]))
        except ValueError:
            return None

    cat_date = dt.date(2026, 12, 4)
    train, held = [], []
    for line in open(data / "SPA-02" / "gcat-satcat.tsv", encoding="utf-8"):
        if line.startswith("#"):
            continue
        c = [x.strip() for x in line.rstrip("\n").split("\t")]
        if len(c) < 40 or c[10] != "Earth":
            continue
        try:
            per, apo, inc = float(c[33]), float(c[35]), float(c[37])
        except ValueError:
            continue
        if per < 100 or apo > 2000 or apo < per:
            continue
        od, dd = parse(c[32]), parse(c[11])
        if od is None:
            continue
        if dd is not None:
            label = 1 if (dd - od).days <= 730 else 0
        elif (cat_date - od).days >= 730:
            label = 0
        else:
            continue
        (train if od.year <= 2009 else held).append(([per, apo, inc], label))
    write_rds1(out / "spa02-real-v1.rds", 8002, 3, train, held)


# ---------------------------------------------------------------- FIN-01
# ECB euro foreign exchange reference rates (free reuse if the source is quoted, "Source: ECB statistics", and the
# statistics are not modified; the rates are only rounded to integers here, as for OCE-01). Every currency of the file
# with a full history. A record is one currency-day with 20 previous daily changes present. Features: the 5 previous
# daily log changes (percent), the 20-day standard deviation of the daily log changes (percent). Label: the next day's
# absolute log change is 1 percent or more. One record in 8 is kept (hash of currency and date). Training part up to 2014,
# held-out 2015 onward.
def build_fin01(data, out):
    import csv
    import io
    import zipfile
    import zlib

    z = zipfile.ZipFile(data / "FIN-01" / "ecb-eurofxref-hist.zip")
    rows = list(csv.reader(io.TextIOWrapper(z.open(z.namelist()[0]), encoding="ascii")))
    head, body = rows[0], rows[1:][::-1]
    train, held = [], []
    for ci, cur in enumerate(head[1:], start=1):
        series = []
        for r in body:
            if len(r) > ci and r[ci] not in ("", "N/A"):
                series.append((r[0], float(r[ci])))
        if len(series) < 3000:
            continue
        ch = [(series[i][0], 100.0 * math.log(series[i][1] / series[i - 1][1])) for i in range(1, len(series))]
        for i in range(20, len(ch) - 1):
            date = ch[i][0]
            if zlib.crc32(date.encode(), zlib.crc32(cur.encode())) % 8 != 0:
                continue
            win = [v for _, v in ch[i - 19:i + 1]]
            mean = sum(win) / 20
            sd = math.sqrt(sum((v - mean) ** 2 for v in win) / 19)
            feats = [ch[i - k][1] for k in range(5)] + [sd]
            (train if int(date[:4]) <= 2014 else held).append((feats, 1 if abs(ch[i + 1][1]) >= 1.0 else 0))
    write_rds1(out / "fin01-real-v1.rds", 15001, 6, train, held)


if __name__ == "__main__":
    name, data, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    {"swx01": build_swx01, "atm04": build_atm04, "phy12": build_phy12, "oce01": build_oce01, "atm03": build_atm03, "spa02": build_spa02, "fin01": build_fin01}[name](data, out)
