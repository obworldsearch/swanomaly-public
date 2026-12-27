"""Synthetic files in the formats of the three sources, to exercise the builders without any download. Never for a genesis.
    python -I fixtures.py <new folder>"""
import json, random, sys
from pathlib import Path

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
rng = random.Random(0)
toi = ["#synthetic fixture", "Source Pipeline,TIC,Full TOI ID,EXOFOP Disposition,TMag Value,Orbital Period Value,Transit Duration Value,Transit Depth Value"]
tic = []
for i in range(1200):
    disp = rng.choice(["CP", "KP", "FP", "FA", "PC"])
    big = 3.0 if disp in ("FP", "FA") else 1.0
    toi.append(f"spoc,{1000 + i},{101 + i}.01,{disp},{rng.uniform(8, 13):.3f},{rng.uniform(0.5, 30):.5f},{rng.uniform(1, 6):.3f},{big * rng.uniform(300, 9000):.1f}")
    tic.append({"ID": str(1000 + i), "Teff": rng.uniform(3500, 7000), "rad": rng.uniform(0.3, 2), "mass": rng.uniform(0.3, 1.6), "d": rng.uniform(20, 800)})
(out / "toi-prime.csv").write_text("\n".join(toi) + "\n")
(out / "tic.json").write_text(json.dumps(tic))
cols = "kepid,kepoi_name,koi_disposition,koi_period,koi_duration,koi_depth,koi_prad,koi_teq,koi_insol,koi_steff,koi_slogg,koi_srad,koi_kepmag"
koi = [cols, ",".join(["integer", "string", "string"] + ["float"] * 10)]
for i in range(3000):
    good = rng.random() < 0.4
    big = 1.0 if good else 3.0
    vals = [rng.uniform(1, 100), rng.uniform(1, 8), big * rng.uniform(100, 3000), big * rng.uniform(0.5, 5), rng.uniform(300, 2000),
            rng.uniform(1, 500), rng.uniform(4000, 6500), rng.uniform(4, 4.8), rng.uniform(0.5, 1.5), rng.uniform(10, 16)]
    koi.append(f"{5000 + i},K{i + 1:05d}.01,{'CONFIRMED' if good else 'FALSE POSITIVE'}," + ",".join(f"{v:.4f}" for v in vals))
(out / "koi-mast.csv").write_text("\n".join(koi) + "\n")
