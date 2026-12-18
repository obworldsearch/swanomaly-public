#!/usr/bin/env python3
"""Chain watch: the monitoring list of the majority-attack study (docs/analysis/majority-attack-study-results-2026-12-16.md), read from public headers only.

Reads the last N headers of a node over JSON-RPC (get_network_info, get_header) and prints one report: the tip and its age against the stall-relief
steps, the share of each table and of the biggest miners over the window, the gaps between blocks, the swing of the difficulty, and any change of
the chain since the last run (a reorganisation, with its depth). It writes nothing but its own small state file. It reads public chain fields only
(rule 2 of the master brief): no seed, no score, no parameter.

  python3 tools/chain-watch.py --rpc http://127.0.0.1:38545 [--window 720] [--state chain-watch-state.json]
  python3 tools/chain-watch.py --selftest          # checks the analysis on synthetic chains, needs no node

Exit code: 0 all quiet, 1 at least one WARN, 2 at least one ALERT, 3 the node could not be read.
Thresholds are the study's: a miner or pool above 30 % of the blocks is a WARN, above 40 % an ALERT (the rewrite of a 30-block deep history
succeeds in about 11 % of the runs at 40 %); a reorganisation of 6 blocks or more is a WARN, of 30 or more an ALERT (the confirmation guidance of
the study); the tip older than the stall-relief grace is a WARN, older than 30 minutes an ALERT. The thresholds are policy, not consensus.
"""
import argparse
import json
import sys
import time
import urllib.error
import urllib.request

TARGET = 120          # seconds, consensus
GRACE = 600           # stall relief grace, consensus (ADR 0151)
BIT = 65536           # difficulty bit unit

MINER_WARN, MINER_ALERT = 0.30, 0.40
REORG_WARN, REORG_ALERT = 6, 30
TIP_ALERT = 1800
TABLE_SKEW = 2.0      # a table with more than this times its fair share is a WARN
SWING_BITS_PER_100 = 2.0


def rpc(url, method, params):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
    req = urllib.request.Request(url, body, {"Content-Type": "application/json"})
    for attempt in range(20):
        try:
            with urllib.request.urlopen(req, timeout=10) as r:
                out = json.load(r)
            break
        except urllib.error.HTTPError as e:
            # The node rate-limits its RPC (seen on the dress rehearsal, 2026-12-16): wait and try again.
            if e.code != 429 or attempt == 19:
                raise
            time.sleep(1 + attempt * 0.5)
    if "error" in out:
        raise RuntimeError(f"{method}: {out['error']}")
    return out["result"]


def fetch(url, window):
    info = rpc(url, "get_network_info", {})
    tip = info["height"]
    low = max(0, tip - window + 1)
    return info, [rpc(url, "get_header", {"height": h})["header"] for h in range(low, tip + 1)]


def analyse(headers, now, previous):
    """headers: oldest first. previous: {height: hash} of the last run. Returns (report lines, alerts as (level, text))."""
    lines, alerts = [], []
    if len(headers) > 1:
        headers = [h for h in headers if h["height"] > 0]   # the genesis block has no miner and no table
    n = len(headers)
    tip = headers[-1]
    age = max(0, now - tip["timestamp"])
    lines.append(f"tip: height {tip['height']}, {age} s old, window {n} blocks (heights {headers[0]['height']} to {tip['height']})")
    if age >= TIP_ALERT:
        alerts.append((2, f"no block for {age // 60} minutes (the stall relief is working only if miners are present)"))
    elif age > GRACE:
        steps = (age - GRACE) // 60
        alerts.append((1, f"tip is {age} s old: past the {GRACE} s grace, the relief has lowered the difficulty by {steps} steps of 60 s"))

    # Shares of the window.
    miners, tables = {}, {}
    for h in headers:
        miners[h["miner"]] = miners.get(h["miner"], 0) + 1
        tables[h["table_id"]] = tables.get(h["table_id"], 0) + 1
    top = sorted(miners.items(), key=lambda kv: -kv[1])[:5]
    lines.append("biggest miners (share of the blocks of the window):")
    for addr, c in top:
        share = c / n
        lines.append(f"  {addr[:12]}...{addr[-6:]}  {c:5d}  {share:6.1%}")
    if n >= 50:
        share = top[0][1] / n
        if share >= MINER_ALERT:
            alerts.append((2, f"one miner address found {share:.0%} of the last {n} blocks (study: 40 % rewrites a 30-block history in about 11 % of the runs)"))
        elif share >= MINER_WARN:
            alerts.append((1, f"one miner address found {share:.0%} of the last {n} blocks (study threshold 30 %)"))
    lines.append(f"distinct miner addresses: {len(miners)}")
    fair = n / max(1, len(tables))
    lines.append("blocks per table (table id: count, times the average):")
    for tid, c in sorted(tables.items()):
        lines.append(f"  {tid:6d}  {c:5d}  x{c / fair:4.2f}")
        if n >= 100 and c > TABLE_SKEW * fair and len(tables) > 1:
            alerts.append((1, f"table {tid} drew {c / fair:.1f} times the average share of blocks"))

    # Gaps and difficulty.
    gaps = [b["timestamp"] - a["timestamp"] for a, b in zip(headers, headers[1:])]
    if gaps:
        gaps_sorted = sorted(gaps)
        mean = sum(gaps) / len(gaps)
        late = sum(1 for g in gaps if g > GRACE)
        lines.append(f"gaps: mean {mean:.0f} s (target {TARGET}), median {gaps_sorted[len(gaps) // 2]} s, longest {max(gaps)} s, "
                     f"{late} gap(s) longer than the {GRACE} s grace")
        if n >= 100 and (mean > 2 * TARGET or mean < TARGET / 2):
            alerts.append((1, f"mean block time {mean:.0f} s is far from the {TARGET} s target"))
    swing = (tip["difficulty_bits"] - headers[0]["difficulty_bits"]) / BIT
    per100 = swing / max(1, n - 1) * 100
    lines.append(f"difficulty L: {headers[0]['difficulty_bits'] / BIT:.2f} bits to {tip['difficulty_bits'] / BIT:.2f} bits ({swing:+.2f} over the window)")
    if n >= 100 and abs(per100) > SWING_BITS_PER_100:
        alerts.append((1, f"difficulty moved {per100:+.1f} bits per 100 blocks: hash power is leaving or arriving fast"))

    # Reorganisation since the last run: the deepest height whose hash changed.
    changed = [h for h, old in previous.items() if int(h) >= headers[0]["height"]
               and any(x["height"] == int(h) and x["hash"] != old for x in headers)]
    if changed:
        low = min(int(h) for h in changed)
        lines.append(f"CHAIN CHANGED since the last run: {len(changed)} block(s) replaced, from height {low}")
        level = 2 if len(changed) >= REORG_ALERT else (1 if len(changed) >= REORG_WARN else 0)
        if level:
            alerts.append((level, f"reorganisation: {len(changed)} blocks replaced from height {low}"))
        else:
            lines.append("  (shallow: within the usual confirmation depth)")
    else:
        lines.append("no change of the chain since the last run")
    return lines, alerts


def report(headers, now, previous):
    lines, alerts = analyse(headers, now, previous)
    print("\n".join(lines))
    for level, text in alerts:
        print(("ALERT: " if level == 2 else "WARN:  ") + text)
    worst = max([lv for lv, _ in alerts], default=0)
    if worst == 0:
        print("all quiet")
    return worst


def selftest():
    def chain(n, miners, tables, gap=120, start=1_800_000_000, diff=20 * BIT, hash_prefix="a"):
        out = []
        for i in range(n):
            out.append({"height": 1000 + i, "hash": f"{hash_prefix}{i}", "timestamp": start + i * gap,
                        "table_id": tables[i % len(tables)], "miner": miners[i % len(miners)],
                        "difficulty_bits": diff, "rarity_bits": 0})
        return out
    ok = True

    def check(name, cond):
        nonlocal ok
        print(("ok   " if cond else "FAIL ") + name)
        ok &= cond

    many = [f"swnm1{i:040d}" for i in range(20)]
    healthy = chain(300, many, [1003, 1004, 9001, 8006, 15001, 23012])
    _, a = analyse(healthy, healthy[-1]["timestamp"] + 60, {})
    check("a healthy chain raises nothing", a == [])

    # 45 % of the blocks to one miner.
    skew = chain(300, [many[0]] * 9 + many[1:12], [1003, 1004, 9001, 8006, 15001, 23012])
    _, a = analyse(skew, skew[-1]["timestamp"] + 60, {})
    check("a 45 % miner is an ALERT", any(lv == 2 for lv, _ in a))

    # 33 % to one miner.
    mid = chain(300, [many[0]] + many[1:3], [1003, 1004, 9001, 8006, 15001, 23012])
    _, a = analyse(mid, mid[-1]["timestamp"] + 60, {})
    check("a 33 % miner is a WARN, not an ALERT", any(lv == 1 for lv, _ in a) and not any(lv == 2 for lv, _ in a))

    # A stalled tip.
    _, a = analyse(healthy, healthy[-1]["timestamp"] + 2000, {})
    check("a tip older than 30 minutes is an ALERT", any(lv == 2 for lv, _ in a))
    _, a = analyse(healthy, healthy[-1]["timestamp"] + 900, {})
    check("a tip past the grace is a WARN", any(lv == 1 for lv, _ in a) and not any(lv == 2 for lv, _ in a))

    # A table that draws far more than its share.
    lopsided = chain(300, many, [1003] * 5 + [1004, 9001])
    _, a = analyse(lopsided, lopsided[-1]["timestamp"] + 60, {})
    check("a table with more than twice its share is a WARN", any("table 1003" in t for _, t in a))

    # Reorganisations.
    prev = {str(h["height"]): h["hash"] for h in healthy}
    forked = [dict(h) for h in healthy]
    for h in forked[-8:]:
        h["hash"] = "b" + h["hash"]
    _, a = analyse(forked, forked[-1]["timestamp"] + 60, prev)
    check("8 replaced blocks are a WARN", any(lv == 1 and "reorganisation" in t for lv, t in a))
    forked = [dict(h) for h in healthy]
    for h in forked[-40:]:
        h["hash"] = "b" + h["hash"]
    _, a = analyse(forked, forked[-1]["timestamp"] + 60, prev)
    check("40 replaced blocks are an ALERT", any(lv == 2 and "reorganisation" in t for lv, t in a))
    _, a = analyse(healthy, healthy[-1]["timestamp"] + 60, prev)
    check("an unchanged chain is not a reorganisation", not any("reorganisation" in t for _, t in a))

    # Difficulty swing.
    swung = chain(300, many, [1003, 1004])
    for i, h in enumerate(swung):
        h["difficulty_bits"] = 20 * BIT - i * BIT // 10
    _, a = analyse(swung, swung[-1]["timestamp"] + 60, {})
    check("a fast fall of the difficulty is a WARN", any("difficulty moved" in t for _, t in a))
    print("selftest passed" if ok else "selftest FAILED")
    return 0 if ok else 1


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--rpc", help="node JSON-RPC endpoint, e.g. http://127.0.0.1:38545")
    p.add_argument("--window", type=int, default=720, help="blocks to read (720 = one day)")
    p.add_argument("--state", default="chain-watch-state.json", help="file where the last hashes are kept")
    p.add_argument("--selftest", action="store_true")
    a = p.parse_args()
    if a.selftest:
        return selftest()
    if not a.rpc:
        p.error("--rpc is required")
    try:
        _, headers = fetch(a.rpc, a.window)
    except Exception as e:  # any network or protocol failure is "could not read"
        print(f"cannot read the node: {e}", file=sys.stderr)
        return 3
    try:
        with open(a.state, encoding="utf-8") as f:
            previous = json.load(f)
    except (OSError, ValueError):
        previous = {}
    worst = report(headers, int(time.time()), previous)
    with open(a.state, "w", encoding="utf-8") as f:
        json.dump({str(h["height"]): h["hash"] for h in headers[-max(a.window, 50):]}, f)
    return worst


if __name__ == "__main__":
    sys.exit(main())
