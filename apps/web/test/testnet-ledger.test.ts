// The published lists of the testnet program: the bytes, the Merkle roots the site shows, and that no address has less than on the
// list first frozen.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";

import { TESTNET_FINAL } from "../lib/site.ts";
import { coins, EXCLUDED_TESTNET_ADDRESSES, FIRST_LEDGER_CSV, LEDGER_CSV, ledgerLines } from "../lib/testnet-ledger.ts";

const DOMAIN = "swanomaly/testnet-ledger/v1";
const CYGNETS = 100_000_000n;

const sha256 = (...parts: (string | Buffer)[]) => parts.reduce((h, p) => h.update(p), createHash("sha256")).digest();

/** The rule of the list (the same as the tool that made it): leaf = address, points, payout; an odd level repeats its last item. */
function merkleRoot(csv: string): string {
  let level = csv
    .trimEnd()
    .split("\n")
    .slice(1)
    .map((line) => {
      const [address, points, , , , , payout] = line.split(",");
      return sha256(DOMAIN, "/leaf\0", `${address}\0${points}\0${payout}`);
    });
  while (level.length > 1) {
    if (level.length % 2) level.push(level[level.length - 1]!);
    const next: typeof level = [];
    for (let i = 0; i < level.length; i += 2) next.push(sha256(DOMAIN, "/node\0", level[i]!, level[i + 1]!));
    level = next;
  }
  return level[0]!.toString("hex");
}

test("both lists are the files that were frozen and recomputed, byte for byte", () => {
  assert.equal(sha256(FIRST_LEDGER_CSV).toString("hex"), "1174e2edaeedcaa89f94ecd79c001828237317a45743ad6c8d5cc27a01abae75");
  assert.equal(sha256(LEDGER_CSV).toString("hex"), "513bec6fd5ebf95b9ca0566a4116ce0dfcb101043b0b7d063b99294853593a88");
});

test("the Merkle roots the site shows are the roots of the two lists", () => {
  assert.equal(merkleRoot(LEDGER_CSV), TESTNET_FINAL.merkleRoot);
  assert.equal(merkleRoot(FIRST_LEDGER_CSV), TESTNET_FINAL.firstMerkleRoot);
});

test("no address has less than on the list first frozen, and the program stays within its pool", () => {
  const lines = ledgerLines();
  assert.equal(lines.length, TESTNET_FINAL.addresses);
  assert.equal(new Set(lines.map((l) => l.address)).size, TESTNET_FINAL.addresses);
  for (const l of lines) {
    assert.ok(l.firstCygnets > 0n && l.cygnets >= l.firstCygnets, `${l.address} has less than before`);
    assert.equal(l.payout, l.excluded ? 0n : l.cygnets / 20n, `${l.address}: 20 tSWNM earn 1 SWNM`);
  }
  const sum = (pick: (l: (typeof lines)[number]) => bigint) => lines.reduce((a, l) => a + pick(l), 0n);
  assert.equal(sum((l) => l.cygnets - l.firstCygnets), 61_414_574_663n);
  assert.equal(lines.filter((l) => l.excluded).length, EXCLUDED_TESTNET_ADDRESSES.length);
  assert.equal(sum((l) => l.payout), 210_356_521_181n);
  assert.ok(sum((l) => l.payout) <= 160_000n * CYGNETS);
  assert.equal(coins(210_356_521_181n), "2,103.56521181");
});
