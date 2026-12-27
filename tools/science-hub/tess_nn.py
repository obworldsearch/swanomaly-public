"""Vetting networks on TESS light curves already on disk (protocol E7). Needs PyTorch and numpy, nothing else.

    python -I tess_nn.py <folder with *_lc.fits> <toi.csv> <out folder>

Participants are simulated: they take their turns on one graphics card. The FITS files are read as data only.
"""

from __future__ import annotations

import csv
import hashlib
import json
import re
import statistics
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from jets import Power, auc  # noqa: E402

FITS_TYPES = {"D": ">f8", "E": ">f4", "J": ">i4", "K": ">i8", "I": ">i2", "B": "u1", "L": "S1"}
BATCH, STEPS, LOCAL_STEPS, SEEDS = 128, 1500, 25, 5
ARMS = [("logistic", 1), ("net32", 1), ("central", 1), ("federated", 4), ("federated", 16), ("ensemble", 4),
        ("ensemble", 16), ("extra", 4)]


def header(body: bytes, at: int):
    cards = {}
    while True:
        block = body[at:at + 2880]
        if len(block) < 2880:
            raise ValueError("truncated FITS header")
        at += 2880
        for i in range(0, 2880, 80):
            card = block[i:i + 80].decode("ascii", "replace")
            key = card[:8].strip()
            if key == "END":
                return cards, at
            if card[8:10] == "= ":
                value = card[10:].strip()
                cards[key] = value[1:].split("'")[0].strip() if value.startswith("'") else value.split("/")[0].strip()


def curve(path: Path):
    """(time, flux) of the quality-0 finite samples of one SPOC file."""
    body = path.read_bytes()
    head, at = header(body, 0)
    size = 0
    if int(head.get("NAXIS", 0)):
        size = abs(int(head["BITPIX"])) // 8
        for i in range(int(head["NAXIS"])):
            size *= int(head[f"NAXIS{i + 1}"])
    at += (size + 2879) // 2880 * 2880
    head, at = header(body, at)
    fields = []
    for i in range(1, int(head["TFIELDS"]) + 1):
        repeat, code = re.match(r"(\d*)([A-Z])", head[f"TFORM{i}"]).groups()
        repeat = int(repeat or 1)
        kind = f"S{repeat}" if code == "A" else FITS_TYPES[code]
        fields.append((head[f"TTYPE{i}"], kind) if code == "A" or repeat == 1 else (head[f"TTYPE{i}"], kind, (repeat,)))
    table = np.frombuffer(body, np.dtype(fields), int(head["NAXIS2"]), at)
    t, f = table["TIME"].astype(float), table["PDCSAP_FLUX"].astype(float)
    ok = (table["QUALITY"] == 0) & np.isfinite(t) & np.isfinite(f)
    return t[ok], f[ok]


def detrend(t, f, hide):
    """f divided by a running median (0.25 d knots, 1.5 d window) that ignores the hidden samples, minus 1."""
    out = np.full(len(t), np.nan)
    breaks = np.r_[0, np.flatnonzero(np.diff(t) > 0.2) + 1, len(t)]
    for a, b in zip(breaks[:-1], breaks[1:]):
        if t[b - 1] - t[a] < 0.5:
            continue
        level, where = [], []
        for k in np.linspace(t[a], t[b - 1], max(2, int((t[b - 1] - t[a]) / 0.25) + 1)):
            lo, hi = np.searchsorted(t[a:b], [k - 0.75, k + 0.75])
            values = f[a + lo:a + hi][~hide[a + lo:a + hi]]
            if len(values) >= 30:
                where.append(k)
                level.append(np.median(values))
        if level:
            out[a:b] = f[a:b] / np.interp(t[a:b], where, level) - 1
    return out


def binned(x, y, low, high, bins):
    """Median of y in equal bins of x over [low, high]; empty bins are 0."""
    out = np.zeros(bins, np.float32)
    inside = (x >= low) & (x < high)
    index = ((x[inside] - low) / (high - low) * bins).astype(int)
    values = y[inside]
    order = np.argsort(index, kind="stable")
    index, values = index[order], values[order]
    edges = np.searchsorted(index, np.arange(bins + 1))
    for i in range(bins):
        if edges[i + 1] > edges[i]:
            out[i] = np.median(values[edges[i]:edges[i + 1]])
    return out


def views(t, f, period, epoch, duration):
    """(global 201, local 4 x 61, 6 numbers) of one signal, or None when the sector holds no transit of it."""
    phase_days = (t - epoch + period / 2) % period - period / 2
    y = detrend(t, f, np.abs(phase_days) < duration)
    keep = np.isfinite(y)
    t, y, phase_days = t[keep], y[keep], phase_days[keep]
    inside = np.abs(phase_days) < duration / 2
    if inside.sum() < 5 or (~inside).sum() < 1000:
        return None
    scatter = float(1.4826 * np.median(np.abs(y - np.median(y)))) or 1e-6
    number = np.round((t - epoch) / period).astype(int)
    depth_of = lambda mask: -float(np.median(y[mask])) if mask.sum() >= 3 else 0.0
    depth = depth_of(inside)
    odd, even = inside & (number % 2 == 1), inside & (number % 2 == 0)
    difference = abs(depth_of(odd) - depth_of(even)) if odd.sum() >= 3 and even.sum() >= 3 else 0.0
    half = (t - epoch) % period - period / 2
    secondary = depth_of(np.abs(half) < duration / 2)
    scale = max(abs(depth), 3 * scatter)
    wide = 2 * duration
    local = [binned(phase_days, y, -wide, wide, 61),
             binned(phase_days[number % 2 == 1], y[number % 2 == 1], -wide, wide, 61),
             binned(phase_days[number % 2 == 0], y[number % 2 == 0], -wide, wide, 61),
             binned(half, y, -wide, wide, 61)]
    whole = binned(phase_days / period, y, -0.5, 0.5, 201)
    clip = lambda a: np.clip(np.asarray(a, np.float32) / scale, -5, 5)
    numbers = np.array([np.log(period), np.log(duration), np.log(max(abs(depth), 1e-6)), difference / scatter,
                        secondary / scatter, np.log(scatter)], np.float32)
    return clip(whole), clip(local), numbers


def samples(folder: Path, table: Path):
    files = {}
    for path in folder.rglob("*lc.fits"):
        found = re.search(r"-(\d{16})-", path.name)
        if found:
            files[int(found.group(1))] = path
    with table.open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    out, skipped, cache = [], 0, {}
    for r in rows:
        label = {"CP": 1, "KP": 1, "FP": 0, "FA": 0}.get(r["tfopwg_disp"])
        tic = int(r["tid"])
        if label is None or tic not in files:
            continue
        try:
            period, epoch = float(r["pl_orbper"]), float(r["pl_tranmid"]) - 2457000
            duration = float(r["pl_trandurh"]) / 24
            if not (period > 0 and 0 < duration < period / 4):
                raise ValueError("unusable ephemeris")
            if tic not in cache:
                cache[tic] = curve(files[tic])
            got = views(*cache[tic], period, epoch, duration)
        except (ValueError, KeyError):
            got = None
        if got is None:
            skipped += 1
            continue
        bucket = hashlib.sha256(str(tic).encode()).digest()[0] / 256
        part = "train" if bucket < 0.6 else "val" if bucket < 0.7 else "test"
        out.append((tic, label, part, *got))
    return out, skipped


def main() -> None:
    import torch

    nn = torch.nn
    folder, table, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    rows, skipped = samples(folder, table)
    device = "cuda" if torch.cuda.is_available() else "cpu"
    data = {}
    for part in ("train", "val", "test"):
        mine = [r for r in rows if r[2] == part]
        data[part] = {"whole": torch.tensor(np.stack([r[3] for r in mine]), device=device).unsqueeze(1),
                      "local": torch.tensor(np.stack([r[4] for r in mine]), device=device),
                      "numbers": torch.tensor(np.stack([r[5] for r in mine]), device=device),
                      "label": torch.tensor([float(r[1]) for r in mine], device=device)}
    mean, std = data["train"]["numbers"].mean(0), data["train"]["numbers"].std(0).clamp(min=1e-6)
    for part in data.values():
        part["numbers"] = (part["numbers"] - mean) / std
    counts = {p: (len(d["label"]), int(d["label"].sum())) for p, d in data.items()}
    print("samples (total, planets)", counts, "skipped", skipped, flush=True)

    def stack(channels, pool):
        return nn.Sequential(nn.Conv1d(channels, 16, 5, padding=2), nn.ReLU(), nn.MaxPool1d(3),
                             nn.Conv1d(16, 32, 5, padding=2), nn.ReLU(), nn.MaxPool1d(3),
                             nn.Conv1d(32, 32, 3, padding=1), nn.ReLU(), nn.AdaptiveMaxPool1d(pool), nn.Flatten())

    class Views(nn.Module):
        def __init__(self):
            super().__init__()
            self.whole, self.local = stack(1, 4), stack(4, 4)
            self.head = nn.Sequential(nn.Linear(262, 64), nn.ReLU(), nn.Dropout(0.3), nn.Linear(64, 1))

        def forward(self, x):
            return self.head(torch.cat([self.whole(x["whole"]), self.local(x["local"]), x["numbers"]], 1)).squeeze(1)

    class Numbers(nn.Module):
        def __init__(self, hidden):
            super().__init__()
            self.net = nn.Linear(6, 1) if not hidden else nn.Sequential(nn.Linear(6, hidden), nn.ReLU(), nn.Linear(hidden, 1))

        def forward(self, x):
            return self.net(x["numbers"]).squeeze(1)

    def fit(model, share, steps, rate, seed, total=None, done=0):
        train = data["train"]
        optimizer = torch.optim.AdamW(model.parameters(), lr=rate, weight_decay=0.01)
        draw = torch.Generator(device=device).manual_seed(seed)
        total = total or steps
        model.train()
        for step in range(steps):
            for group in optimizer.param_groups:
                group["lr"] = rate * 0.5 * (1 + np.cos(np.pi * (done + step) / total))
            pick = share[torch.randint(len(share), (BATCH,), generator=draw, device=device)]
            batch = {k: v[pick] for k, v in train.items()}
            optimizer.zero_grad(set_to_none=True)
            nn.functional.binary_cross_entropy_with_logits(model(batch), batch["label"]).backward()
            optimizer.step()

    def scores(models):
        total = 0
        with torch.no_grad():
            for model in models:
                model.eval()
                total = total + torch.sigmoid(model(data["test"]))
        return (total / len(models)).cpu().numpy()

    def make(seed):
        torch.manual_seed(seed)
        return Views().to(device)

    def arm(name, k, seed):
        order = torch.randperm(counts["train"][0], generator=torch.Generator().manual_seed(seed)).to(device)
        if name in ("logistic", "net32"):
            torch.manual_seed(seed)
            model = Numbers(0 if name == "logistic" else 32).to(device)
            fit(model, order, STEPS, 3e-2, seed)
            return [model]
        if name == "central":
            model = make(seed)
            fit(model, order, STEPS, 2e-3, seed)
            return [model]
        parts = list(order.chunk(k))
        if name == "federated":
            shared, worker = make(seed), make(seed)
            rounds = max(1, STEPS // (k * LOCAL_STEPS))
            for r in range(rounds):
                average = {n: torch.zeros_like(v) for n, v in shared.state_dict().items()}
                for i, share in enumerate(parts):
                    worker.load_state_dict(shared.state_dict())
                    fit(worker, share, LOCAL_STEPS, 2e-3, seed * 100_003 + r * k + i, rounds * LOCAL_STEPS, r * LOCAL_STEPS)
                    for n, v in worker.state_dict().items():
                        average[n] += v / k
                shared.load_state_dict(average)
            return [shared]
        models = []
        for i, share in enumerate(parts):
            model = make(seed * 1000 + i)
            fit(model, order if name == "extra" else share, STEPS if name == "extra" else STEPS // k, 2e-3, seed * 1000 + i)
            models.append(model)
        return models

    label = data["test"]["label"].cpu().numpy()
    results, central = [], []
    for name, k in ARMS:
        for seed in range(1, SEEDS + 1):
            with Power() as power:
                models = arm(name, k, seed)
            score = scores(models)
            if name == "central":
                central.append(score)
            results.append({"arm": name, "k": k, "seed": seed, "auc": auc(score, label), "seconds": power.seconds,
                            "joules": power.joules})
        mine = [r["auc"] for r in results if r["arm"] == name and r["k"] == k]
        print(f"{name:10} k={k:<3} auc={statistics.median(mine):.4f} [{min(mine):.4f},{max(mine):.4f}]", flush=True)
    draw = np.random.default_rng(0)
    boot = []
    for _ in range(2000):
        pick = draw.integers(0, len(label), len(label))
        boot.append(auc(central[len(boot) % len(central)][pick], label[pick]))
    low, high = np.percentile(boot, [2.5, 97.5])
    print(f"central, 95 % interval over test stars: [{low:.3f}, {high:.3f}]")
    (out / "results.json").write_text(json.dumps({"counts": counts, "skipped": skipped, "runs": results,
                                                  "central_interval": [float(low), float(high)]}, indent=1))


if __name__ == "__main__":
    main()
