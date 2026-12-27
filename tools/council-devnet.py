#!/usr/bin/env python3
"""Devnet only: what the Table Council and the founder keys can do to a running chain, on real nodes over p2p.

Run inside the dev image. NODE is the node binary under test, TOOL the `council_tx` example built from this tree
(`cargo build --release -p swanomaly-node --example council_tx`), SCENARIO one of:

  halt-add, halt-upgrade-version, halt-upgrade-range, halt-reweight   on a build from BEFORE ADR 0174: the chain must stop
  refused                                                            on a guarded build: the same transactions never enter
  legit                                                              legitimate decisions, pending changes and emergencies
  rotate                                                             replacement of the founder policies (ADR 0176)
  compat         OLD_NODE (guarded, without ADR 0176) and NODE on one chain: same genesis and history until the first MultisigRotate
  before         NODE is a build without ADR 0176: what two signatures, then one, do to a founder account there

ROTATE=update uses `MultisigUpdate` for the key replacement of `legit` (a build without ADR 0176). Every scenario ends with a
restart of both nodes and a third node synced from genesis. Results: OUT/result.json and OUT/logs. Exit status is non-zero when
a check fails.
"""

import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
import urllib.error
import urllib.request

NODE = os.environ["NODE"]
TOOL = os.environ["TOOL"]
SCENARIO = os.environ["SCENARIO"]
RUN = os.environ.get("RUN", f"/tmp/council/{SCENARIO}")
OUT = os.environ.get("OUT", f"/work/.work/council/{SCENARIO}")
PORT = int(os.environ.get("PORT", "0"))
BLOCK_MS = os.environ.get("BLOCK_MS", "150")
ROTATE = os.environ.get("ROTATE", "rotate")
OLD_NODE = os.environ.get("OLD_NODE", "")
DELAY = 2_160
SWNM = 100_000_000
SWX, FIN, PHY = 9001, 15001, 23012
# A catalogue table without a simulator in any build of the launch chain.
NO_SIMULATOR = "CLI-04"

START = time.time()
RESULT = {"scenario": SCENARIO, "node": NODE, "checks": [], "notes": {}}
RUNNING = []


def log(msg):
    print(f"[{SCENARIO} {time.time() - START:7.1f}s] {msg}", flush=True)


def check(name, ok, detail=""):
    RESULT["checks"].append({"name": name, "ok": bool(ok), "detail": str(detail)[:500]})
    log(f"{'PASS' if ok else 'FAIL'}  {name}  {str(detail)[:300]}")
    return ok


class Node:
    def __init__(self, name, port, binary=None):
        self.name, self.port, self.p2p = name, 28500 + PORT + port, 28600 + PORT + port
        self.binary = binary or NODE
        self.dir, self.proc, self.peer = f"{RUN}/{name}", None, None
        # Node logs stay on the container's own disk while the nodes write them, and are copied to OUT at the end.
        self.logfile = f"{RUN}/logs/{name}.log"

    def start(self, produce=False, boot=None):
        # Never a public name: a node without a boot node would otherwise ask its network's DNS seeds.
        args = [self.binary, "devnet", "--genesis", GENESIS, "--data-dir", self.dir, "--rpc", f"127.0.0.1:{self.port}",
                "--p2p", f"/ip4/127.0.0.1/tcp/{self.p2p}", "--dns-seed", "none.invalid"]
        args += ["--block-time-ms", BLOCK_MS, "--schedule-time"] if produce else ["--no-produce"]
        if boot:
            args += ["--bootnode", f"/ip4/127.0.0.1/tcp/{boot.p2p}/p2p/{boot.peer}"]
        offset = os.path.getsize(self.logfile) if os.path.exists(self.logfile) else 0
        out = open(self.logfile, "ab")
        out.write(f"\n=== start produce={produce}\n".encode())
        env = {**os.environ, "RUST_LOG": "info,libp2p=warn", "NO_COLOR": "1"}
        self.proc = subprocess.Popen(args, stdout=out, stderr=subprocess.STDOUT, env=env)
        RUNNING.append(self)
        for _ in range(900):
            text = re.sub(r"\x1b\[[0-9;]*m", "", self.log_from(offset))
            m = re.search(r"peer_id=([0-9A-Za-z]+)", text)
            if m:
                self.peer = m.group(1)
            if self.proc.poll() is not None:
                raise RuntimeError(f"{self.name} exited: {text[-2000:]}")
            if self.peer and self.try_rpc("get_network_info") is not None:
                return self
            time.sleep(0.2)
        raise RuntimeError(f"{self.name} did not start")

    def log_from(self, offset=0):
        with open(self.logfile, "rb") as f:
            f.seek(offset)
            return f.read().decode("utf-8", "replace")

    def stop(self):
        if self.proc and self.proc.poll() is None:
            self.proc.send_signal(signal.SIGINT)
            try:
                self.proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        self.proc = None
        if self in RUNNING:
            RUNNING.remove(self)

    def try_rpc(self, method, params=None):
        body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}).encode()
        for _ in range(60):
            try:
                req = urllib.request.Request(f"http://127.0.0.1:{self.port}/", body, {"Content-Type": "application/json"})
                with urllib.request.urlopen(req, timeout=60) as r:
                    reply = json.loads(r.read())
            except urllib.error.HTTPError as e:
                if e.code == 429:
                    time.sleep(0.25)
                    continue
                return None
            except OSError:
                return None
            if reply.get("error", {}).get("code") == -32005:
                time.sleep(0.25)
                continue
            return reply.get("result")
        return None

    def rpc(self, method, params=None):
        for _ in range(3):
            r = self.try_rpc(method, params)
            if r is not None:
                return r
            time.sleep(1)
        raise RuntimeError(f"{self.name}: {method} {params} failed")

    def height(self):
        return self.rpc("get_network_info")["height"]

    def header(self, height):
        return self.rpc("get_header", {"height": height})["header"]

    def account(self, name):
        return self.rpc("get_account", {"address": ADDRESS[name]})

    def nonce(self, name):
        return self.account(name)["nonce"]

    def tables(self):
        return self.rpc("get_table_registry")


def wait(what, cond, timeout=900, every=0.3):
    t = time.time()
    while time.time() - t < timeout:
        v = cond()
        if v:
            return v
        time.sleep(every)
    raise RuntimeError(f"timeout waiting for {what}")


def reach(node, height, timeout=5_400):
    wait(f"{node.name} height {height}", lambda: node.height() >= height, timeout, 1.0)


def tool(*args, **env):
    p = subprocess.run([TOOL, *map(str, args)], capture_output=True, text=True, timeout=300,
                       env={**os.environ, **{k: str(v) for k, v in env.items()}})
    if p.returncode:
        raise RuntimeError(f"council_tx {' '.join(map(str, args))[:200]}\n{p.stderr[-800:]}")
    return p.stdout.strip()


def send(node, sender, *words, signers="-", ahead=0, fee_x=2):
    return json.loads(tool(f"127.0.0.1:{node.port}", "send", sender, signers, *words, AHEAD=ahead, FEE_X=fee_x))


def included(node, sender, reply, timeout=600):
    wait(f"inclusion of {reply['id'][:12]} from {sender} ({reply['reply']})", lambda: node.nonce(sender) > reply["nonce"], timeout)


def apply(node, sender, *words, signers="-", fee_x=2):
    reply = send(node, sender, *words, signers=signers, fee_x=fee_x)
    included(node, sender, reply)
    return reply


FEE_STEPS = {}


def refused(node, sender, name, *words, signers="-", blocks=8):
    """Sends a transaction and checks that `blocks` blocks later the sender's nonce has not moved and the registry is the same."""
    # A refused transaction stays in the pool: the next one of the same nonce pays more.
    FEE_STEPS[sender] = FEE_STEPS.get(sender, 2) * 2
    before = (node.nonce(sender), json.dumps(node.account(sender).get("multisig"), sort_keys=True))
    reply = send(node, sender, *words, signers=signers, fee_x=FEE_STEPS[sender])
    reach(node, node.height() + blocks)
    after = (node.nonce(sender), json.dumps(node.account(sender).get("multisig"), sort_keys=True))
    answer = reply["reply"].get("error") or "accepted into the pool"
    return check(name, before == after, f"nonce {before[0]} -> {after[0]}; RPC: {answer}")


def rows(node):
    """table_id -> (status, base weight, version, sponsored weight), as the node answers."""
    reply = node.tables()
    items = reply["tables"] if isinstance(reply, dict) else reply
    out = {}
    for t in items:
        e = t.get("entry", t)
        out[e["table_id"]] = (str(t.get("status")).lower(), e.get("base_weight"), e.get("version"), t.get("sponsored_weight"))
    return out


def active(node):
    return sorted(i for i, r in rows(node).items() if r[0] in ("active", "1"))


def make_genesis(codes, weightless=None):
    g0, g1 = f"{RUN}/g0.json", f"{RUN}/genesis.json"
    subprocess.run([NODE, "genesis", "export-devnet", "--out", g0], check=True, capture_output=True, timeout=300)
    g = json.load(open(g0))
    template = next(t for t in g["tables"] if t["code"] == "SWX-01")
    g["tables"] = [t for t in g["tables"] if t["code"] in codes]
    ids = {t["table_id"] for t in g["tables"]}
    # Model training at every block is left out unless TRAINING=1: it costs most of a devnet block's time, and what decisions do to
    # the models is tested on the state machine.
    if os.environ.get("TRAINING") != "1":
        g.pop("training", None)
    elif "training" in g:
        g["training"]["models"] = [m for m in g["training"]["models"] if m["table_id"] in ids]
    if weightless:
        extra = dict(template, code=weightless, table_id=2004, family=weightless[:3], base_weight=0, public_name="weight zero")
        g["tables"] = sorted(g["tables"] + [extra], key=lambda t: t["table_id"])
    json.dump(g, open(g1, "w"))
    return g1, g


def setup(codes, weightless=None, funds=(), binaries=(None, None)):
    global GENESIS, ADDRESS
    shutil.rmtree(RUN, ignore_errors=True)
    shutil.rmtree(f"{OUT}/logs", ignore_errors=True)
    os.makedirs(f"{RUN}/logs", exist_ok=True)
    os.makedirs(OUT, exist_ok=True)
    GENESIS, _ = make_genesis(codes, weightless)
    ADDRESS = {n: tool("address", n) for n in ("council", "dev-fund", "dev-fund-vesting", "faucet", "user-1", "user-2")}
    a, b = Node("A", 1, binaries[0]), Node("B", 2, binaries[1])
    a.start(produce=True)
    b.start(boot=a)
    reach(a, 5)
    for who, amount in funds:
        apply(a, "faucet", "transfer", who, amount * SWNM)
    return a, b


def restart_and_resync(a, b, stopped=False):
    """Both nodes restarted, then a third synced from genesis: the same headers everywhere."""
    top = a.height()
    a.stop()
    time.sleep(3)
    b_top = b.height()
    b.stop()
    a.start(produce=True)
    b.start(boot=a)
    if stopped:
        time.sleep(30)
        check("still stopped after both nodes restart", a.height() == top, f"height {top} -> {a.height()}")
    else:
        reach(a, top + 20)
        check("the chain goes on after both nodes restart", True, f"{top} -> {a.height()} (B was at {b_top})")
    c = Node("C", 3)
    c.start(boot=a)
    goal = top if stopped else a.height()
    wait("C syncs from genesis", lambda: c.height() >= goal, 1200, 1.0)
    if stopped:
        time.sleep(10)
        check("a fresh node syncs to the same height and no further", c.height() == top, f"C {c.height()}, stopped at {top}")
    differs = None
    for h in sorted({*range(1, goal + 1, max(1, goal // 40)), goal - 1, goal}):
        x, y = a.header(h), c.header(h)
        if (x["hash"], x["state_root"]) != (y["hash"], y["state_root"]):
            differs = h
            break
    check("fresh node: same header hash and state root (about 40 heights and the last)", differs is None,
          f"{goal} blocks" if differs is None else f"differ at {differs}")
    wait("B follows", lambda: b.height() >= goal, 600, 1.0)
    check("B and the fresh node hold the same tip", b.header(goal)["hash"] == c.header(goal)["hash"], f"height {goal}")


def halt(kind):
    weightless = NO_SIMULATOR if kind == "reweight" else None
    # One cheap table: the fewer simulators to replay, the sooner the activation height; the rule does not depend on how many there are.
    a, b = setup(["SWX-01"], weightless, funds=[("council", 10)])
    at = a.height() + DELAY + 15
    if kind == "add":
        words = ("add", "ATM-99", 1_000_000, at)
    elif kind == "upgrade-version":
        words = ("upgrade", SWX, 99, 8, 40, 100, at)
    elif kind == "upgrade-range":
        # SWX-01 v2 has a simulator in this build, but no attempt reaches 900 bits.
        words = ("upgrade", SWX, 2, 900, 1000, 1_000_000, at)
    else:
        words = ("reweight", 2004, 1_000_000, at)
    apply(a, "council", *words)
    check("the transaction is included by the unguarded build", True, f"{words[0]}, activation at {at}")
    reach(a, at - 30)
    check("the chain runs until the activation", True, f"height {a.height()}")
    wait("the chain stops", lambda: stalled(a, 45), 900, 1.0)
    x = a.height()
    check("no block at all once the change is active (45 s)", at - 1 <= x <= at + 60, f"activation {at}, last block {x}")
    errors = [l for l in a.log_from().splitlines() if "ERROR" in l or "WARN" in l]
    RESULT["notes"]["producer_log"] = [e[:300] for e in errors[-3:]]
    RESULT["notes"]["producer_alive"] = a.proc.poll() is None
    restart_and_resync(a, b, stopped=True)


def stalled(node, seconds):
    before = node.height()
    time.sleep(seconds)
    return node.height() == before


def all_refused():
    a, b = setup(["SWX-01", "FIN-01", "PHY-12"], NO_SIMULATOR, funds=[("council", 10)])
    at = a.height() + DELAY + 60
    refused(a, "council", "Add of a table no node can play is refused", "add", "ATM-99", 1_000_000, at)
    refused(a, "council", "Upgrade to a version no node has is refused", "upgrade", SWX, 99, 8, 40, 100, at)
    refused(a, "council", "Upgrade to an unreachable rarity range is refused", "upgrade", SWX, 2, 900, 1000, 100, at)
    refused(a, "council", "Reweight of a weight-0 table is refused", "reweight", 2004, 1_000_000, at)
    check("the registry is unchanged", active(a) == [2004, SWX, FIN, PHY] and rows(a)[2004][1] == 0, rows(a))
    # Every table but one is deprecated, then the last one: refused (rule 1, seen on the guarded build only).
    # FEE_STEPS makes each of these outbid what stayed in the pool.
    fee = FEE_STEPS["council"] * 2
    for table in (SWX, FIN):
        apply(a, "council", "deprecate", table, "now", fee_x=fee)
    FEE_STEPS["council"] = fee * 2
    refused(a, "council", "deprecation of the last drawable table is refused (emergency)", "deprecate", PHY, "now")
    refused(a, "council", "deprecation of the last drawable table is refused (delayed)", "deprecate", PHY, "later")
    check("one drawable table and the weight-0 one remain", active(a) == [2004, PHY], rows(a))
    log(f"running past the activation height {at}")
    reach(a, at + 40)
    check("past the activation height of everything refused, the chain goes on", a.height() >= at + 40, f"height {a.height()}")
    check("nothing activated", active(a) == [2004, PHY] and rows(a)[2004][1] == 0 and SWX in rows(a) and rows(a)[SWX][2] == 1, rows(a))
    restart_and_resync(a, b)


def policy_of(node, name):
    return node.account(name)["multisig"]


def replace(node, account, threshold, members, signers="-", name=None):
    words = ("update", threshold, members) if ROTATE == "update" else ("rotate", threshold, members)
    apply(node, account, *words, signers=signers)
    p = policy_of(node, account)
    check(name or f"{account}: key replacement", p["threshold"] == threshold and len(p["keys"]) == len(members.split(",")),
          f"{ROTATE}: {p['threshold']} of {len(p['keys'])}")


def legit():
    """Three tables (the ATM simulators make devnet blocks far too slow for runs past the activation delay)."""
    a, b = setup(["SWX-01", "FIN-01", "PHY-12"], funds=[("council", 20), ("dev-fund", 20), ("user-1", 20)])
    ids = active(a)
    check("three active tables at genesis", ids == [SWX, FIN, PHY], ids)

    # Spending from the founder accounts, sponsorship by a user and by the vesting account.
    before = a.account("user-2")["balance"]
    apply(a, "council", "transfer", "user-2", SWNM)
    apply(a, "dev-fund", "transfer", "user-2", SWNM)
    check("the Council and the Development Fund spend", a.account("user-2")["balance"] == before + 2 * SWNM)
    apply(a, "user-1", "sponsor", PHY, 3 * SWNM, 1_500)
    # What has unlocked leaves the vesting account every block on the mainnet (ADR 0158): it sponsors with its locked coins.
    wait("coins on the vesting account", lambda: a.account("dev-fund-vesting")["balance"] >= 4 * SWNM, 900, 1.0)
    apply(a, "dev-fund-vesting", "sponsor", SWX, 3 * SWNM, 1_500)
    check("sponsorship by a user and by the vesting account", rows(a)[PHY][3] > 0 and rows(a)[SWX][3] > 0, rows(a))

    # Delayed decisions, an emergency while they are pending, and both remaining tables queued for deprecation.
    at = a.height() + DELAY + 40
    apply(a, "council", "reweight", SWX, 250, at)
    apply(a, "council", "reweight", FIN, 175, at)
    apply(a, "council", "reweight", PHY, 500, at + 20)
    apply(a, "council", "deprecate", FIN, "later")
    apply(a, "council", "deprecate", SWX, "later")
    check("nothing pending has taken effect", active(a) == ids and rows(a)[SWX][1] == 100, rows(a))
    apply(a, "council", "deprecate", PHY, "now")
    check("emergency deprecation from the next block, with changes pending", PHY not in active(a), active(a))
    apply(a, "council", "retire", PHY)
    check("retire of the deprecated table", rows(a)[PHY][0] == "retired", rows(a)[PHY])

    # Key replacement while changes are pending: they stay pending and still apply.
    replace(a, "council", 2, "f0,f1,k1", name="Council key replacement while changes are pending")
    refused(a, "council", "the replaced Council key no longer signs", "transfer", "user-2", SWNM, signers="0:f0,2:f2")
    apply(a, "council", "transfer", "user-2", 1_000, signers="0:f0,2:k1", fee_x=200)
    check("the new Council key signs", True)
    replace(a, "dev-fund", 2, "f0,k1,f2")
    apply(a, "dev-fund", "transfer", "user-2", 1_000, signers="1:k1,2:f2")
    check("the new Development Fund key signs", True)
    wait("spendable coins on the vesting account", lambda: a.account("dev-fund-vesting")["spendable"] >= SWNM // 200, 900, 1.0)
    replace(a, "dev-fund-vesting", 2, "f0,k1,f2")

    reach(a, at + 25)
    r = rows(a)
    check("delayed reweight activates after its delay", r[SWX][1] == 250, r[SWX])
    check("delayed ordinary deprecation of a non-last table activates", FIN not in active(a), r[FIN])
    check("delayed deprecations of both remaining tables keep one: the last signed is skipped", active(a) == [SWX], active(a))
    check("the pending reweight of a table deprecated at the same height writes its weight, the table stays out",
          r[FIN][1] == 175 and r[FIN][0] == "deprecated", r[FIN])
    check("the pending reweight of a retired table changes nothing", r[PHY][1] == 100 and r[PHY][0] == "retired", r[PHY])

    # One table left.
    refused(a, "council", "the last table cannot be deprecated (emergency)", "deprecate", SWX, "now", signers="0:f0,1:f1")
    refused(a, "council", "the last table cannot be deprecated (delayed)", "deprecate", SWX, "later", signers="0:f0,1:f1")
    refused(a, "council", "nor reweighted to 0", "reweight", SWX, 0, a.height() + DELAY + 10, signers="0:f0,1:f1")
    apply(a, "council", "retire", FIN, signers="0:f0,1:f1", fee_x=4_000)
    check("retire after an ordinary deprecation", rows(a)[FIN][0] == "retired", rows(a)[FIN])
    apply(a, "council", "reweight", SWX, 90, a.height() + DELAY + 5, signers="0:f0,1:f1", fee_x=8_000)
    check("a reweight of the last table is still accepted", True)
    top = a.height()
    reach(a, top + 20)
    check("one table is enough for the chain to live", a.height() >= top + 20, f"height {a.height()}")
    restart_and_resync(a, b)


def rotate():
    a, b = setup(["SWX-01", "FIN-01", "PHY-12"], funds=[("council", 20), ("dev-fund", 20)])
    old = json.dumps(policy_of(a, "council"), sort_keys=True)
    # Only the current keys, no proof at all: the old path.
    refused(a, "council", "MultisigUpdate of a founder account is refused", "update", 2, "f0,f1,k1")
    refused(a, "council", "a replacement missing a proof is refused", "rotate", 2, "f0,f1,k1", "no-proof")
    refused(a, "council", "a replacement with another key's signature as proof is refused", "rotate", 2, "f0,f1,k1", "bad-proof")
    refused(a, "council", "threshold 1 is refused", "rotate", 1, "f0,f1,k1")
    refused(a, "council", "2 of 2 (no spare key) is refused", "rotate", 2, "f0,f1")
    refused(a, "council", "3 of 3 (no spare key) is refused", "rotate", 3, "f0,f1,k1")
    refused(a, "council", "one signature cannot replace the policy", "rotate", 2, "k1,k2,k3", signers="0:f0")
    check("the Council's policy is unchanged", json.dumps(policy_of(a, "council"), sort_keys=True) == old)

    # Key f2 is lost: replaced by k1, signed by the two others.
    apply(a, "council", "rotate", 2, "f0,f1,k1", fee_x=4_000)
    check("lost key replaced: 2 of 3 with the new key", len(policy_of(a, "council")["keys"]) == 3 and
          json.dumps(policy_of(a, "council"), sort_keys=True) != old)
    refused(a, "council", "the lost key no longer signs", "transfer", "user-2", SWNM, signers="0:f0,2:f2")
    apply(a, "council", "transfer", "user-2", 1_000, signers="1:f1,2:k1", fee_x=20_000)
    check("the new key signs a payment", True)

    # Development Fund: the operations account, then the vesting account, which needs spendable coins for the fee.
    apply(a, "dev-fund", "rotate", 2, "f0,f1,k1")
    check("the Development Fund's policy is replaced", True)
    vesting = a.account("dev-fund-vesting")
    RESULT["notes"]["vesting_before"] = {k: vesting.get(k) for k in ("balance", "spendable", "nonce")}
    if vesting.get("spendable", 0) == 0:
        reply = send(a, "dev-fund-vesting", "rotate", 2, "f0,f1,k1")
        check("the vesting account cannot pay a replacement before it has spendable coins", "error" in reply["reply"], reply["reply"])
        apply(a, "faucet", "transfer", "dev-fund-vesting", SWNM)
    apply(a, "dev-fund-vesting", "rotate", 2, "f0,f1,k1", fee_x=40)
    check("the vesting account's policy is replaced once it holds spendable coins", a.nonce("dev-fund-vesting") >= 1)

    # Grow to 3 of 5, then move to hybrid keys, then try to go back.
    apply(a, "council", "rotate", 3, "f0,f1,k1,k2,k3", signers="0:f0,1:f1", fee_x=40_000)
    check("2 of 3 grows to 3 of 5", policy_of(a, "council")["threshold"] == 3)
    apply(a, "council", "rotate", 2, "h1,h2,h3", signers="0:f0,1:f1,2:k1", fee_x=40)
    check("Ed25519 keys are replaced by hybrid keys, each proved", len(policy_of(a, "council")["keys"]) == 3)
    FEE_STEPS["council"] = 40
    refused(a, "council", "hybrid keys are never replaced by Ed25519 ones", "rotate", 2, "f0,f1,f2", signers="0:h1,1:h2")
    apply(a, "council", "deprecate", PHY, "now", signers="0:h1,2:h3", fee_x=400)
    check("the hybrid Council deprecates a table", PHY not in active(a), active(a))
    apply(a, "council", "rotate", 2, "h1,h4,h3", signers="0:h1,2:h3", fee_x=40)
    check("a lost hybrid key is replaced", True)
    restart_and_resync(a, b)


def before():
    """NODE is a build WITHOUT ADR 0176: what two signatures can do to a founder account there. Shows the gap, on real nodes."""
    a, b = setup(["SWX-01", "FIN-01", "PHY-12"], funds=[("council", 20)])
    apply(a, "council", "update", 1, "f0,f1,f2")
    check("without ADR 0176: the threshold drops to 1", policy_of(a, "council")["threshold"] == 1)
    held = json.dumps(policy_of(a, "council"), sort_keys=True)
    apply(a, "council", "update", 2, "k7,k8,k9", signers="0:f0", fee_x=40)
    check("without ADR 0176: one key alone then installs three keys that never signed anything",
          json.dumps(policy_of(a, "council"), sort_keys=True) != held and policy_of(a, "council")["threshold"] == 2)
    refused(a, "council", "without ADR 0176: the founder's keys are out for good", "transfer", "user-2", SWNM, signers="0:f0,1:f1")
    restart_and_resync(a, b)


def same_history(x, y, label):
    top = min(x.height(), y.height())
    heights = sorted({*range(0, top + 1, max(1, top // 40)), top})
    differs = next((h for h in heights if (x.header(h)["hash"], x.header(h)["state_root"]) != (y.header(h)["hash"], y.header(h)["state_root"])), None)
    check(label, differs is None, f"{len(heights)} heights up to {top}" if differs is None else f"differ at {differs}")


def compat():
    """OLD_NODE is the guarded build without ADR 0176, NODE the build with it."""
    old, new = setup(["SWX-01", "FIN-01", "PHY-12"], funds=[("council", 10), ("user-1", 10)], binaries=(OLD_NODE, NODE))
    check("same genesis block", old.header(0)["hash"] == new.header(0)["hash"], new.header(0)["hash"])
    apply(old, "user-1", "sponsor", SWX, 3 * SWNM, 1_500)
    apply(old, "council", "deprecate", PHY, "now")
    apply(old, "council", "reweight", SWX, 250, old.height() + DELAY + 20)
    wait("the new build follows", lambda: new.height() >= old.height() - 2, 600, 1.0)
    same_history(old, new, "the new build validates a chain produced by the guarded build (sponsorship, deprecation, reweight)")
    top = old.height()
    old.stop()
    new.stop()
    new.start(produce=True)
    old.start(boot=new)
    apply(new, "council", "transfer", "user-2", SWNM)
    reach(new, top + 40)
    wait("the guarded build follows", lambda: old.height() >= new.height() - 2, 600, 1.0)
    same_history(new, old, "the guarded build validates blocks produced by the new build, without a rotation")
    before = new.height()
    apply(new, "council", "rotate", 2, "f0,f1,k1")
    reach(new, before + 30)
    time.sleep(10)
    check("the build without ADR 0176 stops at the first MultisigRotate", before <= old.height() < new.height() - 10,
          f"guarded {old.height()}, new {new.height()}, rotation sent at {before}: every node needs ADR 0176 from the genesis on")
    old.stop()
    second = Node("B2", 5)
    second.start(boot=new)
    restart_and_resync(new, second)


if __name__ == "__main__":
    ok = False
    try:
        if SCENARIO.startswith("halt-"):
            halt(SCENARIO[len("halt-"):])
        else:
            {"refused": all_refused, "legit": legit, "rotate": rotate, "compat": compat, "before": before}[SCENARIO]()
        ok = all(c["ok"] for c in RESULT["checks"])
    except Exception as exc:  # noqa: BLE001 - the report must be written whatever failed
        import traceback

        traceback.print_exc()
        RESULT["error"] = str(exc)[:2000]
    finally:
        for n in list(RUNNING):
            n.stop()
        RESULT["seconds"] = round(time.time() - START, 1)
        os.makedirs(OUT, exist_ok=True)
        if os.path.isdir(f"{RUN}/logs"):
            shutil.copytree(f"{RUN}/logs", f"{OUT}/logs", dirs_exist_ok=True)
        json.dump(RESULT, open(f"{OUT}/result.json", "w"), indent=1)
        log(f"{sum(c['ok'] for c in RESULT['checks'])}/{len(RESULT['checks'])} checks passed" + ("" if ok else " (FAILED)"))
    sys.exit(0 if ok else 1)
