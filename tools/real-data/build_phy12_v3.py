"""Build the two PHY-12 v3 real-data files (tasks A and B) of docs/analysis/phy12-v3-real-data-protocol-2026-12-15.md.

Run inside the dev image with no network (needs numpy, uproot, awkward from .work/pylib):
  tools/model-vs-real/pyrun.sh tools/real-data/build_phy12_v3.py /data/PHY-12 /work/.work/phy12/out
Reads the two CMS 2012 NanoAOD files already held (never fetches), writes <out>/A/23012.rds and <out>/B/23012.rds (format RDS1) and prints
the counts, the subsampling step k, the base rates of both parts and the SHA-256 of every file. No randomness: every k-th candidate.
"""
import hashlib
import sys
from pathlib import Path

import awkward as ak
import numpy as np
import uproot

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_datasets import write_rds1  # noqa: E402

TABLE_ID = 23012
N_TRAIN, N_HELD = 200_000, 100_000
BRANCHES = ["nMuon", "Muon_pt", "Muon_eta", "Muon_phi", "Muon_mass", "Muon_charge", "Muon_pfRelIso03_all", "Muon_dxy", "Muon_dxyErr", "Muon_dz", "Muon_dzErr"]


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 24), b""):
            h.update(chunk)
    return h.hexdigest()


def candidates(path):
    """All opposite-charge pairs of the two leading muons with 2.0 <= m < 5.0 GeV, in file order: (features A, features B, label)."""
    tree = uproot.open(path)["Events"]
    fa, fb, lab = [], [], []
    for b in tree.iterate(BRANCHES, step_size="100 MB", library="ak"):
        b = b[b["nMuon"] >= 2]
        g = lambda k, i: ak.to_numpy(b[k][:, i]).astype(np.float64)
        pt1, pt2, e1, e2, p1, p2 = g("Muon_pt", 0), g("Muon_pt", 1), g("Muon_eta", 0), g("Muon_eta", 1), g("Muon_phi", 0), g("Muon_phi", 1)
        m1, m2, c1, c2 = g("Muon_mass", 0), g("Muon_mass", 1), g("Muon_charge", 0), g("Muon_charge", 1)
        px1, py1, pz1 = pt1 * np.cos(p1), pt1 * np.sin(p1), pt1 * np.sinh(e1)
        px2, py2, pz2 = pt2 * np.cos(p2), pt2 * np.sin(p2), pt2 * np.sinh(e2)
        en = np.sqrt(px1**2 + py1**2 + pz1**2 + m1**2) + np.sqrt(px2**2 + py2**2 + pz2**2 + m2**2)
        mass = np.sqrt(np.maximum(en**2 - (px1 + px2) ** 2 - (py1 + py2) ** 2 - (pz1 + pz2) ** 2, 0.0))
        ok = (c1 * c2 < 0) & (mass >= 2.0) & (mass < 5.0) & (pt1 > 0) & (pt2 > 0)
        d_eta, cos_dphi = (e1 - e2)[ok], np.cos(p1 - p2)[ok]
        a = np.stack([np.log(pt1[ok]), np.log(pt2[ok]), d_eta, cos_dphi, np.log(np.maximum(np.cosh(d_eta) - cos_dphi, 1e-6))], axis=1)
        iso1, iso2 = g("Muon_pfRelIso03_all", 0)[ok], g("Muon_pfRelIso03_all", 1)[ok]
        sig = lambda v, e, i: np.log1p(np.abs(g(v, i)[ok]) / np.maximum(g(e, i)[ok], 1e-6))
        bf = np.stack([np.log(pt1[ok]), np.log(pt2[ok]), np.log(0.001 + np.maximum(iso1, 0)), np.log(0.001 + np.maximum(iso2, 0)),
                       sig("Muon_dxy", "Muon_dxyErr", 0), sig("Muon_dxy", "Muon_dxyErr", 1), sig("Muon_dz", "Muon_dzErr", 0), sig("Muon_dz", "Muon_dzErr", 1)], axis=1)
        fa.append(a.astype(np.float32))
        fb.append(bf.astype(np.float32))
        lab.append(((mass[ok] >= 3.0) & (mass[ok] <= 3.2)).astype(np.uint8))
    return np.concatenate(fa), np.concatenate(fb), np.concatenate(lab)


def pick(fa, fb, lab, n):
    k = max(1, len(lab) // n)
    idx = np.arange(0, len(lab), k)[:n]
    return k, fa[idx], fb[idx], lab[idx]


def main():
    data, out = Path(sys.argv[1]), Path(sys.argv[2])
    train_path, held_path = data / "cms-12365-Run2012B_DoubleMuParked.root", data / "cms-12366-Run2012C_DoubleMuParked.root"
    print("source", train_path.name, sha256_of(train_path))
    print("source", held_path.name, sha256_of(held_path))
    tr = candidates(train_path)
    print("Run2012B candidates:", len(tr[2]), "positive rate", float(tr[2].mean()))
    he = candidates(held_path)
    print("Run2012C candidates:", len(he[2]), "positive rate", float(he[2].mean()))
    k_tr, tra, trb, trl = pick(*tr, N_TRAIN)
    k_he, hea, heb, hel = pick(*he, N_HELD)
    print("subsample step k: train", k_tr, "held-out", k_he)
    for name, ftr, fhe in (("A", tra, hea), ("B", trb, heb)):
        d = out / name
        d.mkdir(parents=True, exist_ok=True)
        rec = lambda f, l: [(list(map(float, x)), int(y)) for x, y in zip(f, l)]
        write_rds1(d / f"{TABLE_ID}.rds", TABLE_ID, ftr.shape[1], rec(ftr, trl), rec(fhe, hel))


if __name__ == "__main__":
    main()
