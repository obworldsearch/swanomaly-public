"""Deep networks on the CERN top-tagging jets (protocol E6): central against federated, ensemble and configuration search.

    python -I jets.py prepare <folder with train.h5 val.h5 test.h5> <out folder>
    python -I jets.py run <out folder> [--steps 6000] [--seeds 3]
    python -I jets.py report <out folder>

Needs PyTorch, numpy, h5py and hdf5plugin (install-torch.ps1 -JetReader); none of them is needed by the hub, the miner or a node.
Participants are simulated: they take their turns on one graphics card. The jet files are read as data only (no pickle).
"""

from __future__ import annotations

import argparse
import json
import re
import statistics
import subprocess
import threading
import time
from pathlib import Path

import numpy as np

TRAIN, VAL, PARTICLES, BATCH = 200_000, 50_000, 40, 512
LOCAL_STEPS = 50


def column_names(attribute: bytes | str) -> list[str]:
    """The names pandas pickled as text (protocol 0: S'name' or V name lines), read as text; nothing is unpickled."""
    text = attribute.decode("latin-1") if isinstance(attribute, bytes) else str(attribute)
    return [a or b for a, b in re.findall(r"^(?:\(lp\d+\n)?a?(?:S'([^'\n]*)'|V([^\n]*))$", text, re.MULTILINE)]


def columns(table) -> dict[str, tuple[str, int]]:
    """Column name -> (block, position)."""
    found = {}
    for key, value in table.attrs.items():
        match = re.fullmatch(r"(values_block_\d+)_kind", key)
        if match:
            for position, name in enumerate(column_names(value)):
                found[name] = (match.group(1), position)
    return found


def features(four: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """(n, PARTICLES, 4) E,px,py,pz -> per particle numbers, the particle mask, 4 numbers of the whole jet."""
    e, px, py, pz = (four[..., i].astype(np.float64) for i in range(4))
    mask = e > 0
    pt = np.hypot(px, py)
    jet = four.astype(np.float64).sum(axis=1)
    jpt = np.hypot(jet[:, 1], jet[:, 2])
    eta = np.arcsinh(pz / np.maximum(pt, 1e-8))
    jeta = np.arcsinh(jet[:, 3] / np.maximum(jpt, 1e-8))
    phi = np.arctan2(py, px)
    jphi = np.arctan2(jet[:, 2], jet[:, 1])
    deta = np.where(mask, eta - jeta[:, None], 0.0)
    dphi = np.where(mask, (phi - jphi[:, None] + np.pi) % (2 * np.pi) - np.pi, 0.0)
    rel_pt = np.where(mask, np.log(np.maximum(pt, 1e-8) / np.maximum(jpt, 1e-8)[:, None]), 0.0)
    rel_e = np.where(mask, np.log(np.maximum(e, 1e-8) / np.maximum(jet[:, 0], 1e-8)[:, None]), 0.0)
    per = np.stack([rel_pt, rel_e, deta, dphi, np.hypot(deta, dphi)], axis=-1).astype(np.float32)
    mass2 = jet[:, 0] ** 2 - jet[:, 1] ** 2 - jet[:, 2] ** 2 - jet[:, 3] ** 2
    whole = np.stack([np.log(np.sqrt(np.maximum(mass2, 1.0))), np.log(np.maximum(jpt, 1.0)), mask.sum(axis=1).astype(np.float64),
                      pt.max(axis=1) / np.maximum(jpt, 1e-8)], axis=-1).astype(np.float32)
    return per, mask, whole


def prepare(source: Path, out: Path) -> None:
    import h5py
    import hdf5plugin  # noqa: F401  (registers the Blosc filter)

    out.mkdir(parents=True, exist_ok=True)
    for part, limit in (("train", TRAIN), ("val", VAL), ("test", None)):
        with h5py.File(source / f"{part}.h5", "r") as f:
            table = f["table/table"]
            names = columns(table)
            n = len(table) if limit is None else min(limit, len(table))
            label_block, label_at = names["is_signal_new"]
            wanted = [f"{q}_{i}" for i in range(PARTICLES) for q in ("E", "PX", "PY", "PZ")]
            block = names[wanted[0]][0]
            if any(names[w][0] != block for w in wanted):
                raise SystemExit("particle columns are not in one block")
            at = [names[w][1] for w in wanted]
            per = np.zeros((n, PARTICLES, 5), np.float32)
            mask = np.zeros((n, PARTICLES), bool)
            whole = np.zeros((n, 4), np.float32)
            label = np.zeros(n, np.float32)
            for start in range(0, n, 20_000):
                rows = table[start:min(start + 20_000, n)]
                end = start + len(rows)
                per[start:end], mask[start:end], whole[start:end] = features(rows[block][:, at].reshape(-1, PARTICLES, 4))
                label[start:end] = rows[label_block][:, label_at]
        np.savez(out / f"{part}.npz", per=per, mask=mask, whole=whole, label=label)
        print(part, n, "jets,", round(float(label.mean()), 3), "signal", flush=True)


def auc(score: np.ndarray, label: np.ndarray) -> float:
    order = np.argsort(score, kind="stable")
    rank = np.empty(len(score))
    rank[order] = np.arange(1, len(score) + 1)
    positive = label > 0.5
    n1 = int(positive.sum())
    n0 = len(label) - n1
    return float((rank[positive].sum() - n1 * (n1 + 1) / 2) / (n1 * n0))


def rejection(score: np.ndarray, label: np.ndarray, efficiency: float = 0.3) -> float:
    signal = np.sort(score[label > 0.5])
    threshold = signal[int((1 - efficiency) * len(signal))]
    passed = float((score[label <= 0.5] > threshold).mean())
    return 1 / passed if passed > 0 else float("inf")


class Power:
    """Energy of the graphics card while a block runs, from its own reading (about 2 readings a second)."""

    def __enter__(self):
        self.joules, self._stop = 0.0, threading.Event()
        self._thread = threading.Thread(target=self._read, daemon=True)
        self._start = time.time()
        self._thread.start()
        return self

    def _read(self):
        last = time.time()
        while not self._stop.wait(0.5):
            try:
                watts = float(subprocess.check_output(
                    ["nvidia-smi", "--query-gpu=power.draw", "--format=csv,noheader,nounits"], timeout=5).split()[0])
            except (OSError, ValueError, IndexError, subprocess.SubprocessError):
                continue
            now = time.time()
            self.joules += watts * (now - last)
            last = now

    def __exit__(self, *_):
        self._stop.set()
        self._thread.join()
        self.seconds = time.time() - self._start


def networks(torch):
    nn = torch.nn

    class Particles(nn.Module):
        def __init__(self, width: int = 64):
            super().__init__()
            self.width = width
            self.each = nn.Sequential(nn.Linear(5, width), nn.GELU(), nn.Linear(width, width), nn.GELU(),
                                      nn.Linear(width, 2 * width), nn.GELU())
            self.head = nn.Sequential(nn.Linear(4 * width, 2 * width), nn.GELU(), nn.Linear(2 * width, width), nn.GELU(),
                                      nn.Linear(width, 1))

        def forward(self, per, mask, whole):
            x = self.each(per) * mask.unsqueeze(-1)
            total = x.sum(dim=1)
            count = mask.sum(dim=1, keepdim=True).clamp(min=1)
            return self.head(torch.cat([total / 16, total / count], dim=1)).squeeze(1)

    class Whole(nn.Module):
        def __init__(self, hidden: int):
            super().__init__()
            self.net = nn.Linear(4, 1) if not hidden else nn.Sequential(nn.Linear(4, hidden), nn.ReLU(), nn.Linear(hidden, 1))

        def forward(self, per, mask, whole):
            return self.net(whole).squeeze(1)

    return Particles, Whole


class Bench:
    def __init__(self, folder: Path):
        import torch

        self.torch = torch
        self.device = "cuda" if torch.cuda.is_available() else "cpu"
        self.data = {}
        for part in ("train", "val", "test"):
            with np.load(folder / f"{part}.npz") as z:
                self.data[part] = {k: torch.from_numpy(z[k]).to(self.device) for k in ("per", "mask", "whole", "label")}
        train = self.data["train"]
        mean, std = train["whole"].mean(0), train["whole"].std(0).clamp(min=1e-6)
        for part in self.data.values():
            part["whole"] = (part["whole"] - mean) / std
        self.Particles, self.Whole = networks(torch)

    def fit(self, model, rows, steps: int, rate: float, seed: int, total: int | None = None, done: int = 0):
        """`steps` steps on the training rows `rows`; the rate falls to zero along a cosine over `total` steps."""
        torch = self.torch
        data = self.data["train"]
        optimizer = torch.optim.AdamW(model.parameters(), lr=rate, weight_decay=0.01)
        draw = torch.Generator(device=self.device).manual_seed(seed)
        total = total or steps
        loss = torch.nn.functional.binary_cross_entropy_with_logits
        model.train()
        for step in range(steps):
            for group in optimizer.param_groups:
                group["lr"] = rate * 0.5 * (1 + np.cos(np.pi * (done + step) / total))
            pick = rows[torch.randint(len(rows), (BATCH,), generator=draw, device=self.device)]
            optimizer.zero_grad(set_to_none=True)
            loss(model(data["per"][pick], data["mask"][pick], data["whole"][pick]), data["label"][pick]).backward()
            optimizer.step()

    def scores(self, models, part: str) -> np.ndarray:
        torch = self.torch
        data = self.data[part]
        out = 0
        with torch.no_grad():
            for model in models:
                model.eval()
                out = out + torch.cat([torch.sigmoid(model(data["per"][i:i + 4096], data["mask"][i:i + 4096],
                                                           data["whole"][i:i + 4096]))
                                       for i in range(0, len(data["label"]), 4096)])
        return (out / len(models)).cpu().numpy()

    def measure(self, models, part: str = "test") -> dict:
        score, label = self.scores(models, part), self.data[part]["label"].cpu().numpy()
        return {"auc": auc(score, label), "rejection30": rejection(score, label)}

    def shares(self, k: int, seed: int):
        order = self.torch.randperm(len(self.data["train"]["label"]),
                                    generator=self.torch.Generator().manual_seed(seed)).to(self.device)
        return list(order.chunk(k))

    def size(self, model) -> int:
        return 4 * sum(p.numel() for p in model.parameters())

    def make(self, seed: int, width: int = 64):
        self.torch.manual_seed(seed)
        return self.Particles(width).to(self.device)

    def arm(self, name: str, k: int, steps: int, seed: int) -> dict:
        torch = self.torch
        every = self.shares(1, seed)[0]
        moved = 0
        with Power() as power:
            if name in ("logistic", "net32"):
                torch.manual_seed(seed)
                model = self.Whole(0 if name == "logistic" else 32).to(self.device)
                self.fit(model, every, steps, 3e-2, seed)
                models = [model]
            elif name == "central":
                models = [self.make(seed)]
                self.fit(models[0], every, steps, 3e-3, seed)
            elif name == "federated":
                shared, worker = self.make(seed), self.make(seed)
                parts = self.shares(k, seed)
                rounds = max(1, steps // (k * LOCAL_STEPS))
                for r in range(rounds):
                    average = {n: torch.zeros_like(v) for n, v in shared.state_dict().items()}
                    for i, rows in enumerate(parts):
                        worker.load_state_dict(shared.state_dict())
                        # each participant's optimiser starts afresh each round: its state is not sent
                        self.fit(worker, rows, LOCAL_STEPS, 3e-3, seed * 100_003 + r * k + i, total=rounds * LOCAL_STEPS,
                                 done=r * LOCAL_STEPS)
                        for n, v in worker.state_dict().items():
                            average[n] += v / k
                    shared.load_state_dict(average)
                    moved += 2 * k * self.size(shared)
                models = [shared]
            elif name in ("ensemble", "extra"):
                models = []
                for i, rows in enumerate(self.shares(k, seed)):
                    model = self.make(seed * 1000 + i)
                    if name == "extra":
                        self.fit(model, every, steps, 3e-3, seed * 1000 + i)
                    else:
                        self.fit(model, rows, max(1, steps // k), 3e-3, seed * 1000 + i)
                    models.append(model)
                moved = k * self.size(models[0])
            elif name == "search":
                best = None
                configs = [(rate, width) for rate in (1e-3, 3e-3, 1e-2, 2e-2) for width in (32, 48, 64, 96)][:k]
                for i, (rate, width) in enumerate(configs):
                    model = self.make(seed * 1000 + i, width)
                    self.fit(model, every, max(1, steps // k), rate, seed * 1000 + i)
                    held = self.measure([model], "val")["auc"]
                    moved += self.size(model)
                    if best is None or held > best[0]:
                        best = (held, model)
                models = [best[1]]
            else:
                raise ValueError(name)
        out = {"arm": name, "k": k, "seed": seed, "steps": steps, "seconds": power.seconds, "joules": power.joules,
               "bytes": moved, "model_bytes": self.size(models[0]), **self.measure(models)}
        if name == "central":
            out["cpu_check_seconds"] = self.cpu_check(models[0])
        return out

    def cpu_check(self, model) -> float:
        """What a machine without a graphics card pays to score one submitted model on 10,000 jets, one thread."""
        torch = self.torch
        data = {k: v[:10_000].cpu() for k, v in self.data["val"].items()}
        copy = self.Particles(model.width)
        copy.load_state_dict({n: v.cpu() for n, v in model.state_dict().items()})
        copy.eval()
        threads = torch.get_num_threads()
        torch.set_num_threads(1)
        start = time.time()
        with torch.no_grad():
            for i in range(0, 10_000, 1000):
                copy(data["per"][i:i + 1000], data["mask"][i:i + 1000], data["whole"][i:i + 1000])
        seconds = time.time() - start
        torch.set_num_threads(threads)
        return seconds


ARMS = [("logistic", 1), ("net32", 1), ("central", 1), ("federated", 4), ("federated", 16), ("federated", 64),
        ("ensemble", 4), ("ensemble", 16), ("search", 16), ("extra", 4)]


def run(folder: Path, steps: int, seeds: int) -> None:
    bench = Bench(folder)
    results = folder / "results.jsonl"
    done = set()
    if results.exists():
        done = {(r["arm"], r["k"], r["seed"], r["steps"]) for r in map(json.loads, results.read_text().splitlines())}
    for seed in range(1, seeds + 1):
        for name, k in ARMS:
            if (name, k, seed, steps) in done:
                continue
            out = bench.arm(name, k, steps, seed)
            with results.open("a") as f:
                f.write(json.dumps(out) + "\n")
            print(f"{name} k={k} seed={seed} auc={out['auc']:.4f} rej30={out['rejection30']:.0f} "
                  f"{out['seconds']:.0f}s {out['joules'] / 1000:.1f}kJ {out['bytes'] / 1e6:.1f}MB", flush=True)
    print("all done")


def report(folder: Path) -> None:
    rows = [json.loads(line) for line in (folder / "results.jsonl").read_text().splitlines()]
    central = [r["auc"] for r in rows if r["arm"] == "central"]
    for name, k in ARMS:
        mine = [r for r in rows if r["arm"] == name and r["k"] == k]
        if not mine:
            continue
        median = statistics.median(r["auc"] for r in mine)
        if name == "central":
            verdict = "reference"
        elif median >= statistics.median(central) + 0.002 and median > max(central):
            verdict = "gains"
        elif median >= statistics.median(central) - 0.002:
            verdict = "equivalent"
        else:
            verdict = "worse"
        print(f"{name:10} k={k:<3} n={len(mine)} auc={median:.4f} [{min(r['auc'] for r in mine):.4f},"
              f"{max(r['auc'] for r in mine):.4f}] rej30={statistics.median(r['rejection30'] for r in mine):.0f}"
              f" {statistics.median(r['seconds'] for r in mine):.0f}s {statistics.median(r['joules'] for r in mine) / 1000:.1f}kJ"
              f" {statistics.median(r['bytes'] for r in mine) / 1e6:.1f}MB {verdict}")
    checks = [r["cpu_check_seconds"] for r in rows if "cpu_check_seconds" in r]
    if checks:
        print(f"processor check of one model on 10,000 jets, one thread: {statistics.median(checks):.1f} s")


def main() -> None:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="role", required=True)
    p = sub.add_parser("prepare")
    p.add_argument("source", type=Path)
    p.add_argument("out", type=Path)
    r = sub.add_parser("run")
    r.add_argument("folder", type=Path)
    r.add_argument("--steps", type=int, default=6000)
    r.add_argument("--seeds", type=int, default=3)
    s = sub.add_parser("report")
    s.add_argument("folder", type=Path)
    args = parser.parse_args()
    if args.role == "prepare":
        prepare(args.source, args.out)
    elif args.role == "run":
        run(args.folder, args.steps, args.seeds)
    else:
        report(args.folder)


if __name__ == "__main__":
    main()
