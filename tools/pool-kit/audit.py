#!/usr/bin/env python3
"""Recomputes the books of one or more reference pools from the chain, to the cygnet, without the code of the pool.

    audit.py --rpc 127.0.0.1:19545 --pools pools.json

`pools.json` is a list, one entry per pool:

    {"name": "prop", "address": "swnm1...", "data": "run/pool-prop", "fee_bps": 100}
    {"name": "solo", "address": "swnm1...", "data": "run/pool-solo", "fee_bps": 200, "scheme": "solo", "finder_bps": 9184,
     "loyalty": 100, "miners": {"swnm1worker...": ["run/miner3.log"]}}

Read from the chain: every credit of the pool address (balance after the block minus balance before, its own transfers taken out),
the workers' balances and the pool's. The split of a block that holds both the winner reward and shares is checked against the
winner reward worked out here from the emission rules (10 SWNM subsidy rising from 75 % over the first 21,600 blocks, 10 %
development fund, 30 % of the rest to the winner plus half the fees), valid for the first 21,600 blocks of this network. Read from the pool's data directory: the shares it counted (`shares.jsonl`) and what it booked
and paid (`ledger.jsonl`). In the solo scheme the finder of a block is taken from the miners' own logs ("block published"), not from
the pool, when `miners` is given. Exit code 1 when anything differs. Needs Python 3 and the `blake3` package; run it while the chain is
less than 1,440 blocks past the first credit (the node's balance history).
"""

import argparse
import collections
import json
import re
import sys
import time
import urllib.error
import urllib.request

import blake3

LEAF_BYTES = 297
TEMPLATE_BYTES = 201
CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"


def derive(tag, data):
    return blake3.blake3(data, derive_key_context=tag).digest()


def winner_reward(height, fees):
    """The winner reward of a block of the first 21,600, from the emission rules, not from the pool or the node."""
    assert 0 < height < 21_600, height
    subsidy = 1_000_000_000 * (21_600 * 7_500 + height * 2_500) // (21_600 * 10_000)
    mined = subsidy - subsidy * 1_000 // 10_000
    return mined * 3_000 // 10_000 + fees * 5_000 // 10_000


# The part of a listed share's worth paid to the builder of the block that lists it, in basis points (ADR 0177).
SHARE_PRODUCER_BPS = 5_000


def address_bytes(text):
    """The 21 bytes of a Bech32m address (the checksum is not checked: the pool and the node did)."""
    data = [CHARSET.index(c) for c in text[text.rindex("1") + 1 : -6]]
    acc = bits = 0
    out = bytearray()
    for value in data:
        acc = (acc << 5) | value
        bits += 5
        while bits >= 8:
            bits -= 8
            out.append((acc >> bits) & 0xFF)
    assert len(out) == 21, text
    return bytes(out)


class Node:
    def __init__(self, rpc):
        self.url = "http://" + rpc

    def call(self, method, params):
        body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
        for _ in range(600):
            request = urllib.request.Request(self.url, body, {"Content-Type": "application/json"})
            try:
                reply = json.load(urllib.request.urlopen(request, timeout=60))
            except urllib.error.HTTPError as e:
                if e.code != 429:
                    raise
                time.sleep(0.1)
                continue
            if "error" in reply:
                raise SystemExit("%s %s: %s" % (method, params, reply["error"]))
            return reply["result"]
        raise SystemExit("the node keeps refusing: rate limit")


def lines(path):
    with open(path, encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def books(data):
    settled, paid, cursor, first = {}, {}, None, None
    for e in lines(data + "/ledger.jsonl"):
        kind = e["t"]
        if kind == "cursor":
            cursor = e["height"]
            first = e["height"] if first is None else first
        elif kind == "settled":
            settled.setdefault((e["height"], e["hash"], e["kind"]), e)
        elif kind == "void":
            for k in [k for k in settled if k[0] == e["height"] and k[1] == e["hash"]]:
                del settled[k]
        elif kind == "paid":
            paid[e["tx"]] = e
        elif kind == "lost":
            paid.pop(e["tx"], None)
    return settled, paid, first, cursor


class Shares:
    def __init__(self, data):
        self.counts = collections.defaultdict(collections.Counter)
        self.owner = {}
        self.total = collections.Counter()
        self.twice = 0
        counted = set()
        for e in lines(data + "/shares.jsonl"):
            round_key = (e["h"], e["prev"])
            self.owner.setdefault((round_key, e["key"]), e["worker"])
            if not e.get("uncounted"):
                self.twice += (round_key, e["key"]) in counted
                counted.add((round_key, e["key"]))
                self.counts[round_key][e["worker"]] += 1
                self.total[e["worker"]] += 1

    def window(self, first, last):
        out = collections.Counter()
        for (height, _), counts in self.counts.items():
            if first <= height <= last:
                out.update(counts)
        return out


def split(amount, counts):
    total = sum(counts.values())
    return {w: amount * n // total for w, n in counts.items() if amount * n // total > 0} if total else None


def published(miners):
    """(block hash -> worker) from the miners' logs."""
    found = {}
    for worker, logs in miners.items():
        for path in logs:
            with open(path, encoding="utf-8", errors="replace") as f:
                for line in f:
                    line = re.sub(r"\x1b\[[0-9;]*m", "", line)
                    m = re.search(r"block published.*?hash=([0-9a-f]{64})", line)
                    if m:
                        found[m.group(1)] = worker
    return found


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--rpc", required=True)
    parser.add_argument("--pools", required=True)
    args = parser.parse_args()
    node = Node(args.rpc)
    with open(args.pools, encoding="utf-8") as f:
        pools = json.load(f)
    failures = []

    def fail(what):
        failures.append(what)
        if len(failures) <= 30:
            print("FAIL", what)

    for p in pools:
        p["settled"], p["paid"], p["first"], p["cursor"] = books(p["data"])
        p["shares"] = Shares(p["data"])
        p["bytes"] = address_bytes(p["address"])
        p["found"] = published(p.get("miners", {}))

    tip = node.call("get_network_info", {})["height"]
    first = min(p["first"] for p in pools)
    blocks = {}

    def block(height):
        if height not in blocks:
            blocks[height] = node.call("get_block", {"height": height})
        return blocks[height]

    balances = {}

    def balance_at(address, height):
        if (address, height) not in balances:
            balances[(address, height)] = node.call("get_balance_at", {"address": address, "height": height})["balance"]
        return balances[(address, height)]

    per_leaf = collections.defaultdict(dict)
    paid_by_all, checked = collections.Counter(), set()
    for p in pools:
        for e in p["paid"].values():
            paid_by_all[e["worker"]] += e["amount"]
    for p in pools:
        credits, later, fees_paid, finder_from_log, finder_from_pool, mixed = {}, 0, 0, 0, 0, 0
        winners, listed = {}, {}
        for height in range(first + 1, tip + 1):
            b = block(height)
            header, txs, leaves_count = b["header"], b["transactions"], b["share_payouts"]
            raw = bytes.fromhex(b["raw"])
            leaves = [raw[len(raw) - LEAF_BYTES * (leaves_count - i) :][:LEAF_BYTES] for i in range(leaves_count)]
            mine = [leaf for leaf in leaves if leaf[180:TEMPLATE_BYTES] == p["bytes"]]
            out = inn = 0
            for t in txs:
                if t["sender"] == p["address"]:
                    out += t["fee"] + t.get("amount", 0)
                    fees_paid += t["fee"]
                elif t["kind"] == "transfer" and t["to"] == p["address"]:
                    inn += t["amount"]
            won = header["miner"] == p["address"]
            if not won and not mine:
                continue
            credit = balance_at(p["address"], height) - balance_at(p["address"], height - 1) + out - inn
            if height > p["cursor"]:
                later += credit
                continue
            if height <= p["first"]:
                continue
            credits[height] = (credit, won, mine, header)
            listed[height] = leaves_count
            if won:
                winners[height] = winner_reward(height, sum(t["fee"] for t in txs))

        booked = collections.defaultdict(list)
        for (height, hash_, kind), e in p["settled"].items():
            booked[height].append(e)
            if height not in credits or credits[height][3]["hash"] != hash_:
                fail("%s: a booking at height %d that the chain did not credit" % (p["name"], height))

        print("%s: shares counted %d, the same attempt counted twice: %d" % (p["name"], sum(p["shares"].total.values()), p["shares"].twice))
        if p["shares"].twice:
            fail("%s: %d attempts counted more than once" % (p["name"], p["shares"].twice))
        solo = p.get("scheme") == "solo"
        expected_earned = collections.Counter()
        kept_fee = kept_rest = 0
        for height, (credit, won, mine, header) in sorted(credits.items()):
            entries = {e["kind"]: e for e in booked.get(height, [])}
            if sum(e["amount"] for e in entries.values()) != credit:
                fail("%s: block %d credited %d, booked %s" % (p["name"], height, credit, {k: e["amount"] for k, e in entries.items()}))
                continue
            if "unattributed" in entries:
                fail("%s: block %d unattributed (%d cygnets)" % (p["name"], height, entries["unattributed"]["amount"]))
                continue
            # Listed shares can be worth nothing (the share pool is still empty in the first block of a chain): the chain then credited
            # nothing for them, and there is nothing to book.
            worthless = bool(mine) and "shares" not in entries and credit == (winners[height] if won else 0)
            if won != ("winner" in entries) or (bool(mine) and not worthless) != ("shares" in entries):
                fail("%s: block %d parts %s, winner %s, paid shares %d" % (p["name"], height, list(entries), won, len(mine)))
                continue
            mixed += won and bool(mine)
            if won:
                # The block's side of the credit: the winner reward and the builder's part of every listed share, all worth the same.
                extra = entries["winner"]["amount"] - winners[height]
                part = extra // listed[height] if listed[height] else 0
                exact = extra == part * listed[height] and extra >= 0
                if exact and mine and not worthless:
                    paid_each, over = divmod(entries["shares"]["amount"], len(mine))
                    exact = over == 0 and any(
                        v * SHARE_PRODUCER_BPS // 10_000 == part and v - part == paid_each for v in range(2 * paid_each - 2, 2 * paid_each + 3)
                    )
                if not exact:
                    fail("%s: block %d winner side booked %d, the emission rules give %d and %d listed shares" % (p["name"], height, entries["winner"]["amount"], winners[height], listed[height]))
            for kind, e in entries.items():
                amount = e["amount"]
                fee = amount * p["fee_bps"] // 10_000
                net = amount - fee
                if kind == "winner":
                    round_key = (height, header["prev_hash"])
                    if solo:
                        finder = p["found"].get(header["hash"])
                        if finder is None:
                            template = raw_template(block(height))
                            key = derive("swanomaly/v1/seed", derive("swanomaly/v1/template", template) + bytes.fromhex(header["nonce"]))
                            finder = p["shares"].owner.get((round_key, key.hex()))
                            finder_from_pool += 1
                        else:
                            finder_from_log += 1
                        part = net * p["finder_bps"] // 10_000
                        rest = net - part
                        window = p["shares"].window(height - p["loyalty"] + 1, height) if p["loyalty"] > 1 else p["shares"].counts.get(round_key, {})
                        owed = collections.Counter({finder: part})
                        if rest:
                            owed.update(split(rest, window) or {})
                        owed = {w: a for w, a in owed.items() if a > 0}
                    else:
                        owed = split(net, p["shares"].counts.get(round_key, {}))
                else:
                    per_leaf[height][p["name"]] = amount / len(mine)
                    round_key = (height, header["prev_hash"])
                    if solo:
                        owners = collections.Counter()
                        for leaf in mine:
                            key = derive("swanomaly/v1/seed", derive("swanomaly/v1/template", leaf[:TEMPLATE_BYTES]) + leaf[201:233])
                            owner = p["shares"].owner.get((round_key, key.hex()))
                            if owner is not None:
                                owners[owner] += 1
                        owed = {w: net * n // len(mine) for w, n in owners.items() if net * n // len(mine) > 0}
                    else:
                        owed = split(net, p["shares"].counts.get(round_key, {}))
                got = {part["worker"]: part["amount"] for part in e["parts"]}
                if owed != got or e["fee"] != fee or e["remainder"] != net - sum(got.values()):
                    fail("%s: block %d %s: expected %s fee %d, booked %s fee %d" % (p["name"], height, kind, owed, fee, got, e["fee"]))
                expected_earned.update(got)
                kept_fee += e["fee"]
                kept_rest += e["remainder"]

        paid = collections.Counter()
        for e in p["paid"].values():
            paid[e["worker"]] += e["amount"]
        on_chain = 0
        for worker in sorted(set(expected_earned) | set(paid)):
            account = node.call("get_account", {"address": worker})
            on_chain += account["balance"]
            # One account may be paid by several pools: its balance answers to all the books together, checked once.
            if worker not in checked and account["balance"] != paid_by_all[worker]:
                fail("worker %s has %d on the chain, the audited pools say they paid %d" % (worker[-8:], account["balance"], paid_by_all[worker]))
            checked.add(worker)
            if paid[worker] > expected_earned[worker]:
                fail("%s: worker %s was paid %d and earned %d" % (p["name"], worker[-8:], paid[worker], expected_earned[worker]))
        total = sum(c[0] for c in credits.values())
        # At the height the blocks were read up to: the chain may have moved on since.
        pool_balance = balance_at(p["address"], tip)
        start = balance_at(p["address"], p["first"])
        if pool_balance != start + total + later - sum(paid.values()) - fees_paid:
            fail("%s: pool balance %d, expected %d" % (p["name"], pool_balance, start + total + later - sum(paid.values()) - fees_paid))
        unpaid = sum(expected_earned.values()) - sum(paid.values())
        print("%s: blocks %d..%d, %d paying blocks (%d with both parts), credited %d" % (p["name"], p["first"] + 1, p["cursor"], len(credits), mixed, total))
        print("%s: workers %d, earned %d = paid %d + not yet paid %d; on the workers' accounts %d" % (p["name"], len(expected_earned), sum(expected_earned.values()), sum(paid.values()), unpaid, on_chain))
        print("%s: kept fees %d, remainders %d; fees of the payments %d; pool balance %d (credit not booked yet %d)" % (p["name"], kept_fee, kept_rest, fees_paid, pool_balance, later))
        if total != kept_fee + kept_rest + sum(expected_earned.values()):
            fail("%s: credits %d are not fees + remainders + parts" % (p["name"], total))
        if solo:
            print("%s: finder of %d blocks taken from the miners' logs, of %d from the pool's record" % (p["name"], finder_from_log, finder_from_pool))

    both = [v for v in per_leaf.values() if len(v) > 1]
    for v in both:
        if len(set(v.values())) != 1:
            fail("one block pays its shares different amounts: %s" % v)
    print("blocks whose paid shares went to several pools: %d" % len(both))
    print("AUDIT PASS" if not failures else "AUDIT FAIL (%d)" % len(failures))
    return 1 if failures else 0


def raw_template(b):
    return bytes.fromhex(b["raw"])[:TEMPLATE_BYTES]


if __name__ == "__main__":
    sys.exit(main())
