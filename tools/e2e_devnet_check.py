#!/usr/bin/env python3
"""Sampler, checker and block exporter for tools/e2e-heavy-devnet.sh and tools/e2e-soak-devnet.sh (pre-testnet end-to-end runs).

`sample`: polls every node over JSON-RPC (a node that is down is skipped), records the wall time at which each node first showed each
height, and every `--check-every` blocks compares, on all nodes, the header (hash and state root) at that height; whenever every node
reports the same height it also compares the tips and `get_model` of every AI table (identical JSON). It counts the ERROR lines of the
node logs at each check. Stops at `--target` height, at `--until-miner-blocks` blocks of each of `--tables` mined by `--payout`, at
`--max-seconds`, or when the `--stop-file` exists.
`final`: waits for the nodes to reach the same height, compares every header on every node and the final models, then prints the
per-table figures (blocks, real-miner blocks, shares paid, time between blocks, lag of the followers behind node A).
`export`: writes the raw blocks of node A (one hex line per height) for the replay-cost measurement.

Devnet tool: standard library only, localhost only.
"""

import argparse
import http.client
import json
import re
import statistics
import sys
import time

AI_TABLES = [1003, 1004, 4001, 8002, 9001, 14001, 15001, 23012]
ANSI = re.compile(r"\x1b\[[0-9;]*m")
ERROR_LINE = re.compile(r"\bERROR\b")


def rpc(port, method, params=None, timeout=60):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}})
    reply = {}
    for _ in range(60):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
        try:
            conn.request("POST", "/", body, {"Content-Type": "application/json"})
            reply = json.loads(conn.getresponse().read())
        finally:
            conn.close()
        err = reply.get("error")
        if err and "rate" in str(err.get("message", "")):
            time.sleep(0.25)
            continue
        return reply
    return reply


def result(port, method, params=None):
    reply = rpc(port, method, params)
    if "error" in reply:
        raise RuntimeError(f"{method} on {port}: {reply['error']}")
    return reply["result"]


def info(port):
    r = result(port, "get_network_info")
    return r["height"], r["tip"]


def parse_nodes(items):
    return {n.split("=")[0]: int(n.split("=")[1]) for n in items}


def error_lines(paths):
    count = 0
    first = []
    for path in paths:
        try:
            for line in open(path, errors="replace"):
                if ERROR_LINE.search(ANSI.sub("", line)):
                    count += 1
                    if len(first) < 5:
                        first.append(f"{path}: {ANSI.sub('', line).strip()[:200]}")
        except OSError:
            pass
    return count, first


def sample(args):
    ports = parse_nodes(args.nodes)
    first_seen = {name: {} for name in ports}
    out = open(args.samples, "a", buffering=1)
    t0 = time.time()
    last_checked = 0
    checks = {"headers": 0, "header_mismatch": 0, "same_height_polls": 0, "model_compared": 0, "model_mismatch": 0, "forks_seen": 0, "forks_settled": 0, "tip_mismatch": 0}
    fork_since = None
    miner_blocks = {t: 0 for t in args.tables}
    scanned = 0
    while True:
        now = time.time() - t0
        row = {"t": round(now, 2)}
        for name, port in ports.items():
            try:
                height, tip = info(port)
            except Exception:  # noqa: BLE001  node down or starting
                continue
            row[name] = {"height": height, "tip": tip}
            first_seen[name].setdefault(height, round(now, 2))
        out.write(json.dumps(row) + "\n")
        heights = {n: row[n]["height"] for n in ports if n in row}

        if len(heights) == len(ports):
            low = min(heights.values())
            # Same height on every node at this poll: tips and models must be identical.
            if len(set(heights.values())) == 1:
                checks["same_height_polls"] += 1
                tips = {row[n]["tip"] for n in ports}
                if len(tips) != 1:
                    # Two miners on two nodes (or a restarted producer) make a fork of one block possible: the next block settles it. Only a fork
                    # that is still there 120 s later is a failure.
                    if fork_since is None:
                        fork_since = (low, now)
                        checks["forks_seen"] += 1
                        print(f"FORK at equal height {low} (t={now:.0f}s): tips { {n: row[n]['tip'][:12] for n in ports} }", flush=True)
                    elif now - fork_since[1] > 120 and not fork_since[0] < 0:
                        checks["tip_mismatch"] += 1
                        print(f"FORK NOT SETTLED after {now - fork_since[1]:.0f} s at height {low}", flush=True)
                        fork_since = (-1, now)
                elif fork_since is not None:
                    if fork_since[0] >= 0:
                        checks["forks_settled"] += 1
                        print(f"fork of height {fork_since[0]} settled after {now - fork_since[1]:.0f} s (all tips equal at height {low})", flush=True)
                    fork_since = None
                if len(tips) == 1 and checks["same_height_polls"] % 4 == 1:
                    for table in AI_TABLES:
                        try:
                            ms = {n: result(p, "get_model", {"table_id": table}) for n, p in ports.items()}
                        except Exception:  # noqa: BLE001
                            continue
                        # The reply carries the height it was read at: only replies read at one height can be compared.
                        hs = {n: m["height"] for n, m in ms.items()}
                        if len(set(hs.values())) == 1:
                            checks["model_compared"] += 1
                            if len({json.dumps(m, sort_keys=True) for m in ms.values()}) != 1:
                                checks["model_mismatch"] += 1
                                print(f"MODEL MISMATCH table {table} at height {hs}", flush=True)
            while last_checked + args.check_every + 6 <= low:
                last_checked += args.check_every
                try:
                    per = {n: result(p, "get_header", {"height": last_checked})["header"] for n, p in ports.items()}
                except Exception as e:  # noqa: BLE001
                    print(f"check at {last_checked}: could not read ({e})", flush=True)
                    continue
                checks["headers"] += 1
                same = len({(h["hash"], h["state_root"]) for h in per.values()}) == 1
                if not same:
                    checks["header_mismatch"] += 1
                errors, first = error_lines(args.logs)
                models = {n: result(p, "get_model", {"table_id": AI_TABLES[0]})["model_hash"][:12] for n, p in ports.items()}
                print(
                    f"CHECK height {last_checked} (t={now:.0f}s, heights {heights}): hash+state_root identical on {len(per)} nodes: {same}; "
                    f"model {AI_TABLES[0]} hash prefix per node {models}; ERROR lines in node logs: {errors}"
                    + ("" if not first else f" first: {first}"),
                    flush=True,
                )
        if args.until_miner_blocks and "A" in heights:
            top = heights["A"]
            while scanned < top:
                scanned += 1
                try:
                    h = result(ports["A"], "get_header", {"height": scanned})["header"]
                except Exception:  # noqa: BLE001
                    scanned -= 1
                    break
                if h["miner"] == args.payout and h["table_id"] in miner_blocks:
                    miner_blocks[h["table_id"]] += 1
            if all(v >= args.until_miner_blocks for v in miner_blocks.values()):
                print(f"STOP: every table has {args.until_miner_blocks} real-miner blocks: {miner_blocks}", flush=True)
                break
        if args.target and heights.get("A", 0) >= args.target:
            print(f"STOP: node A reached {args.target}", flush=True)
            break
        if now >= args.max_seconds:
            print(f"STOP: time limit {args.max_seconds}s; real-miner blocks {miner_blocks}", flush=True)
            break
        if args.stop_file and __import__("os").path.exists(args.stop_file):
            print("STOP: stop file", flush=True)
            break
        time.sleep(args.period)
    json.dump({n: {str(h): t for h, t in d.items()} for n, d in first_seen.items()}, open(args.samples + ".first_seen.json", "w"))
    print("CHECK SUMMARY:", json.dumps(checks), "miner blocks", miner_blocks, flush=True)
    return 0


def final(args):
    ports = parse_nodes(args.nodes)
    deadline = time.time() + args.wait
    while True:
        heights = {name: info(p)[0] for name, p in ports.items()}
        if len(set(heights.values())) == 1:
            break
        if time.time() > deadline:
            print("FAIL: the nodes did not reach the same height:", heights)
            return 1
        time.sleep(2)
    top = heights["A"]
    print(f"nodes at height {top}: {heights}")
    ok = True
    headers = {}
    first_bad = None
    for h in range(1, top + 1):
        row = {name: result(p, "get_header", {"height": h})["header"] for name, p in ports.items()}
        headers[h] = row["A"]
        if len({(r["hash"], r["state_root"]) for r in row.values()}) != 1 and first_bad is None:
            first_bad = h
            print(f"DIVERGENCE at height {h}: " + json.dumps({n: (r["hash"], r["state_root"]) for n, r in row.items()}))
            ok = False
    print(f"headers 1..{top} compared on {len(ports)} nodes: {'all identical (hash and state root)' if first_bad is None else 'DIVERGENCE'}")
    for table in AI_TABLES:
        per = {name: result(p, "get_model", {"table_id": table}) for name, p in ports.items()}
        same = len({json.dumps(m, sort_keys=True) for m in per.values()}) == 1
        print(f"table {table}: version {per['A']['version']} model_hash {per['A']['model_hash'][:16]}... identical on all nodes: {same}")
        ok &= same

    first_seen = {}
    try:
        raw = json.load(open(args.samples + ".first_seen.json"))
        first_seen = {n: {int(h): t for h, t in d.items()} for n, d in raw.items()}
    except OSError:
        pass
    by_table = {}
    for h, hd in headers.items():
        by_table.setdefault(hd["table_id"], []).append(h)
    shares = {}
    print()
    print(f"{'table':>6} {'blocks':>6} {'miner':>5} {'prod.':>5} | {'interval s: miner blocks (median/mean/max)':<46} | {'producer blocks (median/mean)':<30} | lag B-A s (miner / prod.) | lag C-A s (miner / prod.)")
    for table in sorted(by_table):
        hs = by_table[table]
        mined = [h for h in hs if headers[h]["miner"] == args.payout]
        produced = [h for h in hs if headers[h]["miner"] != args.payout]

        def interval(heights_):
            a = first_seen.get("A", {})
            return [a[h] - a[h - 1] for h in heights_ if h in a and h - 1 in a]

        def lag(node, heights_):
            a, n = first_seen.get("A", {}), first_seen.get(node, {})
            return [n[h] - a[h] for h in heights_ if h in a and h in n]

        def stats(v, full=True):
            if not v:
                return "n/a"
            return f"{statistics.median(v):.1f}/{statistics.mean(v):.1f}" + (f"/{max(v):.1f}" if full else "")

        if table in args.tables or mined:
            print(
                f"{table:>6} {len(hs):>6} {len(mined):>5} {len(produced):>5} | {stats(interval(mined)):<46} | {stats(interval(produced), False):<30} | "
                f"{stats(lag('B', mined), False)} / {stats(lag('B', produced), False)} | {stats(lag('C', mined), False)} / {stats(lag('C', produced), False)}"
            )
    miners = {}
    for hd in headers.values():
        miners[hd["miner"]] = miners.get(hd["miner"], 0) + 1
    print("blocks per miner address:", {f"{m[:14]}..": n for m, n in miners.items()})
    print("difficulty bits seen (min/max):", min(h["difficulty_bits"] for h in headers.values()) / 65536, max(h["difficulty_bits"] for h in headers.values()) / 65536)
    # Share payouts per block (one get_block per height of the real miner's tables is enough).
    paid = 0
    blocks_with_shares = 0
    for h in headers:
        if headers[h]["miner"] == args.payout:
            b = result(ports["A"], "get_block", {"height": h})
            n = b["share_payouts"]
            paid += n
            blocks_with_shares += 1 if n else 0
    print(f"share payouts carried by the real miner's blocks: {paid} (in {blocks_with_shares} blocks)")
    print("OVERALL:", "OK" if ok else "FAILED")
    return 0 if ok else 1


def export(args):
    port = parse_nodes(args.nodes)["A"]
    top = info(port)[0]
    with open(args.out, "w") as f:
        for h in range(1, top + 1):
            f.write(result(port, "get_block", {"height": h})["raw"] + "\n")
    print(f"exported {top} blocks to {args.out}")
    return 0


def main():
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["sample", "final", "export"])
    p.add_argument("--nodes", nargs="+", required=True, help="name=port, A first")
    p.add_argument("--samples", default="samples.jsonl")
    p.add_argument("--target", type=int, default=0)
    p.add_argument("--period", type=float, default=0.5)
    p.add_argument("--check-every", type=int, default=50)
    p.add_argument("--payout", default="")
    p.add_argument("--tables", type=int, nargs="*", default=[])
    p.add_argument("--until-miner-blocks", type=int, default=0)
    p.add_argument("--max-seconds", type=float, default=1e9)
    p.add_argument("--stop-file", default="")
    p.add_argument("--logs", nargs="*", default=[])
    p.add_argument("--wait", type=float, default=900)
    p.add_argument("--out", default="blocks.hex")
    args = p.parse_args()
    return {"sample": sample, "final": final, "export": export}[args.mode](args)


if __name__ == "__main__":
    sys.exit(main())
