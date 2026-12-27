"""Downloads exactly the three sources of docs/analysis/solution-a-data-protocol-2026-12-26.md into a NEW EMPTY folder and records
URL, size, SHA-256 and terms in MANIFEST.json. Refuses more than 100 MB in all. Standard library only:
    python -I fetch.py <new folder>
Run it only with the founder's consent to these downloads."""
import csv, hashlib, io, json, sys, time, urllib.parse, urllib.request
from pathlib import Path

LIMIT = 100_000_000
TOI_URL = "https://arxiv.org/src/2103.12538v2/anc/prime_mission_toi_catalog_20210217.csv"
KOI_URL = "https://archive.stsci.edu/kepler/koi/search.php?" + urllib.parse.urlencode(
    {"action": "Search", "outputformat": "CSV", "max_records": 20000, "selectedColumnsCsv":
     "kepid,kepoi_name,koi_disposition,koi_period,koi_duration,koi_depth,koi_prad,koi_teq,koi_insol,koi_steff,koi_slogg,koi_srad,koi_kepmag"})
TIC_URL = "https://mast.stsci.edu/api/v0/invoke"
total = 0


def get(url, data=None):
    global total
    req = urllib.request.Request(url, data=data, headers={"User-Agent": "research-client"})
    with urllib.request.urlopen(req, timeout=300) as r:
        body = r.read(LIMIT - total + 1)
    total += len(body)
    if total > LIMIT:
        raise SystemExit("more than 100 MB: stopped, a new consent is needed")
    return body


def keep(out, manifest, name, url, body, terms):
    (out / name).write_bytes(body)
    manifest.append({"file": name, "url": url, "bytes": len(body), "sha256": hashlib.sha256(body).hexdigest(), "terms": terms,
                     "utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())})
    print(name, len(body), manifest[-1]["sha256"])


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise SystemExit("the folder is not empty")
    manifest = []
    toi = get(TOI_URL)
    keep(out, manifest, "toi-prime.csv", TOI_URL, toi, "CC BY 4.0, https://arxiv.org/abs/2103.12538")
    koi = get(KOI_URL)
    keep(out, manifest, "koi-mast.csv", KOI_URL, koi, "https://archive.stsci.edu/publishing/data-use ; "
         "https://catalog.data.gov/dataset/kepler-objects-of-interest-koi")
    print("KOI header (the MAST field names could not be confirmed before the download):", koi.splitlines()[0][:600] if koi else koi)
    text = "\n".join(l for l in toi.decode("utf-8-sig").splitlines() if not l.startswith("#"))
    rows = csv.DictReader(io.StringIO(text))
    ids = sorted({int(r[next(k for k in r if k.strip().upper() == "TIC")]) for r in rows})
    data = []
    for i in range(0, len(ids), 500):
        req = {"service": "Mast.Catalogs.Filtered.Tic.Rows", "format": "json", "pagesize": 2000, "page": 1,
               "params": {"columns": "ID,Teff,rad,mass,d,Tmag", "filters": [{"paramName": "ID", "values": ids[i:i + 500]}]}}
        got = json.loads(get(TIC_URL, urllib.parse.urlencode({"request": json.dumps(req)}).encode()))
        if got.get("status") != "COMPLETE":
            raise SystemExit(f"TIC query not complete: {got.get('status')} {got.get('msg')}")
        data += got["data"]
    body = json.dumps(data, sort_keys=True).encode()
    keep(out, manifest, "tic.json", TIC_URL, body, "https://archive.stsci.edu/publishing/data-use (CC0 for most MAST data)")
    (out / "MANIFEST.json").write_text(json.dumps(manifest, indent=1))
    print("tic ids asked", len(ids), "rows", len(data), "total bytes", total)


if __name__ == "__main__":
    main()
