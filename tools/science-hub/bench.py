"""Measurements of `docs/analysis/ai-science-hub-protocol-2026-12-25.md`. Participants are simulated, on one machine.

    python -I tools/science-hub/bench.py participants <data dir> <out dir> [--seconds 3000]   (GPU)
    python -I tools/science-hub/bench.py sequential   <data dir> <out dir> [--threads 8]      (CPU)
    python -I tools/science-hub/bench.py report       <data dir> <out dir>

Each command saves as it goes and resumes where it stopped.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import statistics
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import backends as B  # noqa: E402
import datasets as D  # noqa: E402
import net as N  # noqa: E402
import science as S  # noqa: E402

LEVELS = {1: 5, 10: 5, 100: 5, 1_000: 3}  # participants: samples
ROUNDS = 6
PER_UNIT = S.CPU_CANDIDATES_PER_THREAD
SEQUENTIAL_HIDDEN = (0, 8, 32)
SEQUENTIAL_RATES = (1_024, 4_096, 16_384)
SEQUENTIAL_MARKS = (4_000, 16_000, 64_000, 256_000)
SEQUENTIAL_CLIP = 1 << 16


def miner_id(sample: int, n: int) -> bytes:
    return S.tagged("simulated participant", sample.to_bytes(4, "little"), n.to_bytes(8, "little"))


def save(path: Path, value: dict) -> None:
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(value))
    tmp.replace(path)


def one_round(records: D.Records, champion: S.Model, error: int, participants: int, sample: int, round_no: int,
              backend, chunk: int = 500) -> tuple[S.Model, int, bool]:
    """The champion after a round of honest participants: what `science.Hub` reaches with the same units."""
    champion_id = champion.id()
    best = None  # (error, position, job, result): a tie goes to the first candidate, as in one list
    for start in range(0, participants, chunk):  # in pieces: memory stays bounded, the result is the same
        jobs = []
        for n in range(start, min(start + chunk, participants)):
            seed = S.unit_seed(records.sha256, champion_id, miner_id(sample, n), round_no)
            jobs += [S.derive(records.dim, champion, seed, j) for j in range(PER_UNIT)]
        results = backend.run(records, jobs, S.BATCH, S.STEPS)
        i = min(range(len(jobs)), key=lambda i: (results[i].error, i))
        found = (results[i].error, start * PER_UNIT + i, jobs[i].hidden, results[i].weights)
        if best is None or found[:2] < best[:2]:
            best = found
    if best[0] * S.MARGIN >= error * (S.MARGIN - 1):
        return champion, error, False
    return S.Model(best[2], best[3]), best[0], True


def participants(data_dir: Path, out: Path, seconds: float, largest: int) -> None:
    names = sorted(json.loads((data_dir / "manifest.json").read_text()))
    backend = B.Cuda()
    deadline = time.monotonic() + seconds
    for level, samples in LEVELS.items():
        if level > largest:  # the largest level needs the most memory: it can be run later
            continue
        for sample in range(samples):
            for name in names:
                path = out / f"p-{name}-{level}-{sample}.json"
                state = json.loads(path.read_text()) if path.exists() else {"rounds": []}
                if len(state["rounds"]) >= ROUNDS:
                    continue
                selection, test = D.load(data_dir, name), D.load(data_dir, name, "test")
                if state["rounds"]:
                    last = state["rounds"][-1]
                    champion = S.Model(last["hidden"], tuple(state["weights"]))
                    error = last["error"]
                else:
                    champion = S.zero_model(selection.dim)
                    error = backend.run(selection, [B.Job(0, 0, 0, 0, champion.weights)], 1, 0)[0].error
                for round_no in range(len(state["rounds"]), ROUNDS):
                    if time.monotonic() > deadline:
                        print(f"stopped at {path.stem}; run again to continue")
                        return
                    started = time.monotonic()
                    champion, error, moved = one_round(selection, champion, error, level, sample, round_no, backend)
                    state["weights"] = list(champion.weights)
                    state["rounds"].append({
                        "hidden": champion.hidden, "error": error, "moved": moved,
                        "selection": S.skill(backend, selection, champion), "test": S.skill(backend, test, champion),
                        "seconds": round(time.monotonic() - started, 2)})
                    save(path, state)
                print(f"{path.stem}: test {state['rounds'][-1]['test']:+.4f}", flush=True)
    print("all done")


def sequential_one(data_dir: Path, out: Path, name: str, hidden: int, lr: int) -> str:
    path = out / f"s-{name}-{hidden}-{lr}.json"
    state = json.loads(path.read_text()) if path.exists() else {"marks": []}
    selection, test = D.load(data_dir, name), D.load(data_dir, name, "test")
    backend = B.Cpu(1)
    if state["marks"]:
        weights, rng = tuple(state["weights"]), state["state"]
        done = state["marks"][-1]["steps"]
    else:
        seed = S.tagged("sequential", name.encode(), hidden.to_bytes(4, "little"), lr.to_bytes(8, "little"))
        weights, rng, done = S.fresh_weights(selection.dim, hidden, seed), int.from_bytes(seed[:8], "little"), 0
    for mark in SEQUENTIAL_MARKS:
        if mark <= done:
            continue
        r = backend.run(selection, [B.Job(lr, SEQUENTIAL_CLIP, rng, hidden, weights)], S.BATCH, mark - done)[0]
        weights, rng, done = r.weights, r.state, mark
        model = S.Model(hidden, weights)
        state["weights"], state["state"] = list(weights), rng
        state["marks"].append({"steps": mark, "selection": 1 - r.error / selection.baseline(),
                               "test": S.skill(backend, test, model)})
        save(path, state)
    return path.stem


def sequential(data_dir: Path, out: Path, threads: int) -> None:
    names = sorted(json.loads((data_dir / "manifest.json").read_text()))
    with concurrent.futures.ThreadPoolExecutor(threads) as pool:  # the work is in subprocesses
        runs = [pool.submit(sequential_one, data_dir, out, n, h, lr)
                for n in names for h in SEQUENTIAL_HIDDEN for lr in SEQUENTIAL_RATES]
        for f in concurrent.futures.as_completed(runs):
            print(f.result(), flush=True)
    print("all done")


def real(data_dir: Path, out: Path, rounds: int, threads: int) -> None:
    """The real hub over HTTP with two worker processes on this one machine: a CPU miner and a GPU miner. Times the hub's
    checking (it has no GPU) against the miners' computing."""
    data = N.load(data_dir, "")
    ledger = out / "real.jsonl"
    ledger.unlink(missing_ok=True)
    hub = S.Hub(B.verifier(2), ledger)
    for name, records in data.items():
        hub.add(name, records)
    service = N.Service(hub)
    checks = []

    def timed(route):
        def call(miner, msg):
            started = time.perf_counter()
            reply = route(miner, msg)
            checks.append((miner, route.__name__, time.perf_counter() - started))
            return reply

        return call

    service.submit, service.open = timed(service.submit), timed(service.open)
    listener = N.server(service, 0)
    listener.timeout = 0.2
    url = f"http://127.0.0.1:{listener.server_address[1]}"
    command = [sys.executable, "-I", str(Path(N.__file__)), "worker", str(data_dir), "--opt-in", "--url", url,
               "--units", str(rounds)]
    logs = {kind: (out / f"real-{kind}.log").open("w") for kind in ("cpu", "gpu")}
    workers = {"cpu": subprocess.Popen([*command, "--device", "cpu", "--threads", str(threads)], stdout=logs["cpu"]),
               "gpu": subprocess.Popen([*command, "--device", "gpu"], stdout=logs["gpu"])}
    deadline = time.monotonic() + 900
    while any(w.poll() is None for w in workers.values()) and time.monotonic() < deadline:
        listener.handle_request()
        if len(service.units) == 2 and not service.pending and all(u is None for u in service.units.values()):
            service.close_round()
    for worker in workers.values():
        worker.kill() if worker.poll() is None else None
    listener.server_close()
    for log in logs.values():
        log.close()
    kinds = {bytes.fromhex(miner): "gpu" if gpu else "cpu"
             for miner, gpu in service.db.execute("SELECT miner, gpu FROM workers")}
    for kind in ("cpu", "gpu"):
        print(f"--- {kind} worker\n{(out / f'real-{kind}.log').read_text().strip()}")
        spent = [t for miner, _, t in checks if kinds[miner] == kind]
        print(f"hub checking of its units: {sum(spent):.2f} s CPU wall for {len(spent) // 2} units")
    events = S.read_ledger(ledger)
    print("ledger events:", len(events), "champions moved:", sum(t.version for t in hub.tasks.values()))


def report(data_dir: Path, out: Path) -> None:
    names = sorted(json.loads((data_dir / "manifest.json").read_text()))
    references = json.loads((out / "references.json").read_text()) if (out / "references.json").exists() else {}
    print("| Task | " + " | ".join(f"{n:,}" for n in LEVELS) + " | sequential, one machine | float logistic | float network |")
    print("|---|" + "---|" * (len(LEVELS) + 3))
    for name in names:
        cells = []
        for level, samples in LEVELS.items():
            got = []
            for sample in range(samples):
                path = out / f"p-{name}-{level}-{sample}.json"
                if path.exists():
                    rounds = json.loads(path.read_text())["rounds"]
                    if len(rounds) >= ROUNDS:
                        got.append(rounds[-1])
            if len(got) < samples:
                cells.append(f"incomplete ({len(got)}/{samples})")
                continue
            tests = [r["test"] for r in got]
            gap = statistics.median(r["selection"] - r["test"] for r in got)
            cells.append(f"{statistics.median(tests):.3f} [{min(tests):.3f}, {max(tests):.3f}] gap {gap:+.3f}")
        best = None
        for hidden in SEQUENTIAL_HIDDEN:
            for lr in SEQUENTIAL_RATES:
                path = out / f"s-{name}-{hidden}-{lr}.json"
                if path.exists():
                    for mark in json.loads(path.read_text())["marks"]:
                        if best is None or mark["selection"] > best["selection"]:
                            best = {**mark, "hidden": hidden}
        cells.append(f"{best['test']:.3f} (h{best['hidden']}, {best['steps']:,} steps)" if best else "not run")
        for key in ("logistic", "network"):
            value = references.get(name, {}).get(key)
            cells.append(f"{value['test']:.3f}" if value else "not run")
        print(f"| {name} | " + " | ".join(cells) + " |")
    if "storm" in references and "persistence" in references["storm"]:
        print(f"\nstorm, logistic on past Kp alone: test {references['storm']['persistence']['test']:.3f}")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("what", choices=("participants", "sequential", "report", "real"))
    parser.add_argument("data", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seconds", type=float, default=3_000.0)
    parser.add_argument("--threads", type=int, default=8)
    parser.add_argument("--largest", type=int, default=max(LEVELS), help="largest participant level to run now")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    N.low_priority()
    if args.what == "participants":
        participants(args.data, args.out, args.seconds, args.largest)
    elif args.what == "real":
        real(args.data, args.out, ROUNDS, args.threads)
    elif args.what == "sequential":
        sequential(args.data, args.out, args.threads)
    else:
        report(args.data, args.out)


if __name__ == "__main__":
    main()
