#!/usr/bin/env python3
"""Sampler and checker for tools/train-window-devnet.sh (ADR 0142, stage 3).

`sample`: polls the nodes over JSON-RPC until node A reaches `--target`, writing one JSON line per poll (tip, and `get_model` of every
AI table) to `--samples`; it polls every second around the window close (height 1439) so the closing is caught.
`final`: once the producer and the miner are stopped, waits for the followers to reach the same height, then compares every header
(hash and state root) of every node, the final `get_model` of every table on every node, the model hashes of the samples taken at the
same height on different nodes, and checks the frozen window record against what the headers say.

Devnet tool: standard library only, localhost only.
"""

import argparse
import http.client
import json
import sys
import time

AI_TABLES = [1003, 1004, 4001, 8002, 9001, 14001, 15001, 23012]
WINDOW = 720
H_HELDOUT = 8


def rpc(port, method, params=None, timeout=60):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}})
    for attempt in range(40):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
        try:
            conn.request("POST", "/", body, {"Content-Type": "application/json"})
            reply = json.loads(conn.getresponse().read())
        finally:
            conn.close()
        err = reply.get("error")
        if err and "rate" in str(err.get("message", "")):
            time.sleep(0.2)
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


def sample(args):
    nodes = dict(n.split("=") for n in args.nodes)
    out = open(args.samples, "a", buffering=1)
    t0 = time.time()
    while True:
        row = {"t": round(time.time() - t0, 1)}
        for name, port in nodes.items():
            try:
                height, tip = info(int(port))
            except Exception:  # noqa: BLE001  node not started yet or busy
                continue
            node = {"height": height, "tip": tip, "models": {}}
            t_template = time.time()
            if name == "A" and args.payout and height % 3 == 0:
                try:
                    tpl = result(int(port), "get_template", {"miner": args.payout})
                    node["template"] = {"height": tpl["height"], "table_id": tpl["table_id"],
                                        "ms": round((time.time() - t_template) * 1000)}
                except Exception:  # noqa: BLE001
                    pass
            for table in AI_TABLES:
                try:
                    m = result(int(port), "get_model", {"table_id": table})
                except Exception:  # noqa: BLE001
                    continue
                node["models"][str(table)] = {k: m[k] for k in (
                    "height", "version", "model_hash", "open_window", "last_frozen_window")}
            row[name] = node
        out.write(json.dumps(row) + "\n")
        if "A" in row and row["A"]["height"] >= args.target:
            return 0
        a = row.get("A", {}).get("height", 0)
        time.sleep(0.7 if WINDOW * 2 - 10 <= a <= WINDOW * 2 + 6 else args.period)


def final(args):
    ports = {n.split("=")[0]: int(n.split("=")[1]) for n in args.nodes}
    deadline = time.time() + 900
    while True:
        heights = {name: info(p)[0] for name, p in ports.items()}
        if len(set(heights.values())) == 1:
            break
        if time.time() > deadline:
            print("FAIL: the nodes did not reach the same height:", heights)
            return 1
        time.sleep(5)
    top = heights["A"]
    print(f"nodes at height {top}: {heights}")
    ok = True

    # 1. Every header on every node: same hash and same state root.
    headers = {}
    first_bad = None
    for h in range(1, top + 1):
        row = {}
        for name, p in ports.items():
            row[name] = result(p, "get_header", {"height": h})["header"]
            time.sleep(0.012)
        headers[h] = row["A"]
        keys = {(r["hash"], r["state_root"]) for r in row.values()}
        if len(keys) != 1 and first_bad is None:
            first_bad = h
            print(f"DIVERGENCE at height {h}: " + json.dumps({n: (r['hash'], r['state_root']) for n, r in row.items()}))
            ok = False
    print(f"headers 1..{top} compared on {len(ports)} nodes: {'all identical (hash and state root)' if first_bad is None else 'DIVERGENCE'}")

    # 2. Final models: identical on every node.
    final_models = {}
    for table in AI_TABLES:
        per_node = {name: result(p, "get_model", {"table_id": table}) for name, p in ports.items()}
        final_models[table] = per_node["A"]
        same = all(json.dumps(m, sort_keys=True) == json.dumps(per_node["A"], sort_keys=True) for m in per_node.values())
        print(f"table {table}: version {per_node['A']['version']} model_hash {per_node['A']['model_hash'][:16]}... "
              f"identical on all nodes: {same}")
        ok &= same

    # 3. Samples taken at the same height on different nodes.
    compared = mismatched = 0
    seen = {}
    for line in open(args.samples):
        row = json.loads(line)
        for name in ports:
            for table, m in row.get(name, {}).get("models", {}).items():
                seen.setdefault((table, m["height"]), {})[name] = m["model_hash"]
    for (table, height), per in seen.items():
        if len(per) >= 2:
            compared += 1
            if len(set(per.values())) != 1:
                mismatched += 1
                print(f"MODEL HASH MISMATCH table {table} height {height}: {per}")
    print(f"model hashes sampled at equal heights on two or more nodes: {compared} comparisons, {mismatched} mismatches, "
          f"over {len({h for (_, h) in seen})} distinct heights")
    ok &= mismatched == 0

    # 4. The frozen record at the close, against the headers.
    by_table = {}
    for h, hd in headers.items():
        by_table.setdefault(hd["table_id"], []).append(h)
    print("blocks per table in the chain:", {t: len(v) for t, v in sorted(by_table.items())})
    miners = {}
    for h, hd in headers.items():
        miners.setdefault((hd["miner"], hd["table_id"]), []).append(h)
    print("blocks per (miner address, table):", {f"{m[:12]}..:{t}": len(v) for (m, t), v in sorted(miners.items())})
    for table in AI_TABLES:
        m = final_models[table]
        frozen = m.get("last_frozen_window")
        hs = by_table.get(table, [])
        scored = [h for h in hs if WINDOW <= h <= 2 * WINDOW - 1]
        steps_to_close = [h for h in hs if h <= 2 * WINDOW - 1]
        if top < 2 * WINDOW - 1:
            continue
        if frozen is None:
            print(f"table {table}: NO frozen record (window blocks drawn: {len(scored)})")
            ok &= len(scored) == 0
            continue
        score, base, n = int(frozen["score_num"]), int(frozen["baseline_num"]), frozen["n"]
        sane = (n >= 0 and score >= 0 and base >= 0 and score <= n * 2**32 and base <= n * 2**32
                and n <= H_HELDOUT * len(scored))
        brier = f"{score / (n << 32):.5f} / {base / (n << 32):.5f}" if n else "n/a"
        print(f"table {table}: frozen window {frozen['window']} first_version {frozen['first_version']} model_version "
              f"{frozen['model_version']} n {n} (max {H_HELDOUT * len(scored)} = H x {len(scored)} blocks in 720..1439) "
              f"score {score} baseline {base} per-run brier (model / baseline) {brier}; "
              f"steps up to 1439: {len(steps_to_close)}; sane: {sane}")
        ok &= sane
    print("OVERALL:", "OK" if ok else "FAILED")
    return 0 if ok else 1


def main():
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["sample", "final"])
    p.add_argument("--nodes", nargs="+", required=True, help="name=port, A first")
    p.add_argument("--samples", required=True)
    p.add_argument("--target", type=int, default=1445)
    p.add_argument("--period", type=float, default=20)
    p.add_argument("--payout", default="")
    args = p.parse_args()
    return sample(args) if args.mode == "sample" else final(args)


if __name__ == "__main__":
    sys.exit(main())
