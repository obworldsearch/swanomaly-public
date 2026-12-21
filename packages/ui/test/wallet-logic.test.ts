// The pure helpers of the wallet screens: balance parts, what arrived, the trail built from the real history, the QR
// geometry, the hold timing and the recent recipients.
import assert from "node:assert/strict";
import { test } from "node:test";

import { HOLD_MS, balanceTrail, dotsPath, holdProgress, netOf, qrGeometry, receivedSince, recentRecipients, splitBalance, trailPath } from "../src/wallet-logic.ts";

const ME = "swnm1me";
const THEM = "swnm1them";
const tx = (o: Partial<{ sender: string; recipient: string | null; amount: number | null; fee: number; kind: string }>) => ({ sender: THEM, recipient: ME, amount: 100, fee: 10, kind: "transfer", ...o });

test("a balance keeps at least two decimals, at most eight, and groups thousands", () => {
  assert.deepEqual(splitBalance(1_250_000_000), { whole: "12", fraction: "50" });
  assert.deepEqual(splitBalance(0), { whole: "0", fraction: "00" });
  assert.deepEqual(splitBalance(123_456_789_012_345), { whole: "1,234,567", fraction: "89012345" });
  assert.deepEqual(splitBalance(100_000_001), { whole: "1", fraction: "00000001" });
});

test("only an increase between two known reads counts as received", () => {
  assert.equal(receivedSince(100, 350), 250);
  assert.equal(receivedSince(350, 350), null);
  assert.equal(receivedSince(350, 100), null);
  assert.equal(receivedSince(null, 100), null);
  assert.equal(receivedSince(100, null), null);
});

test("a transaction's effect on a balance includes the fee only for the sender", () => {
  assert.equal(netOf(tx({}), ME), 100);
  assert.equal(netOf(tx({ sender: ME, recipient: THEM }), ME), -110);
  assert.equal(netOf(tx({ sender: ME, recipient: ME }), ME), -10);
  assert.equal(netOf(tx({ kind: "policy" }), ME), null);
  assert.equal(netOf(tx({ amount: null }), ME), null);
  assert.equal(netOf(tx({ sender: THEM, recipient: "swnm1other" }), ME), null);
});

test("the trail walks back from the current balance and ends on it", () => {
  // newest first: sent 50 (+10 fee), then received 300; the balance now is 240.
  const history = [tx({ sender: ME, recipient: THEM, amount: 50, fee: 10 }), tx({ amount: 300 })];
  assert.deepEqual(balanceTrail(240, history, ME), [0, 300, 240]);
});

test("a trail that cannot be placed or does not add up is not drawn", () => {
  assert.equal(balanceTrail(null, [tx({})], ME), null);
  assert.equal(balanceTrail(100, [], ME), null);
  assert.equal(balanceTrail(100, [tx({ kind: "reward" })], ME), null);
  // The history says 500 arrived, but the balance is 100: walking back would go below zero.
  assert.equal(balanceTrail(100, [tx({ amount: 500 })], ME), null);
  assert.equal(balanceTrail(500, Array.from({ length: 40 }, () => tx({ amount: 1, fee: 0 })), ME)!.length, 25);
});

test("QR geometry leaves the finder zones to the finders and centres the dots", () => {
  const n = 21;
  const matrix = Array.from({ length: n }, (_, y) => Array.from({ length: n }, (_, x) => (x + y) % 3 === 0));
  const g = qrGeometry(matrix, 2);
  assert.equal(g.size, 25);
  assert.deepEqual(g.finders, [[2, 2], [16, 2], [2, 16]]);
  const outside = matrix.flat().filter((on, i) => {
    const x = i % n;
    const y = Math.floor(i / n);
    const inF = (x < 7 && y < 7) || (x >= n - 7 && y < 7) || (x < 7 && y >= n - 7);
    return on && !inF;
  }).length;
  assert.equal(g.dots.length, outside);
  assert.ok(g.dots.every(([x, y]) => x > 2 && y > 2 && x < 23 && y < 23));
  assert.equal(dotsPath([[3.5, 3.5]]).startsWith("M3.04 3.5a0.46 0.46"), true);
});

test("the hold closes in a second and a fifth and never goes past it", () => {
  assert.equal(holdProgress(0), 0);
  assert.equal(holdProgress(-5), 0);
  assert.equal(holdProgress(HOLD_MS / 2), 0.5);
  assert.equal(holdProgress(HOLD_MS * 3), 1);
  assert.equal(HOLD_MS, 1200);
});

test("recent recipients are the distinct addresses paid, newest first, and nothing received", () => {
  const rows = [
    { direction: "sent" as const, counterparty: "a" },
    { direction: "received" as const, counterparty: "z" },
    { direction: "sent" as const, counterparty: "b" },
    { direction: "sent" as const, counterparty: "a" },
    { direction: "moved" as const, counterparty: "m" },
    { direction: "sent" as const, counterparty: "c" },
    { direction: "sent" as const, counterparty: "d" },
  ];
  assert.deepEqual(recentRecipients(rows), ["a", "b", "c"]);
  assert.deepEqual(recentRecipients([]), []);
});

test("a trail path closes its area on the baseline and a flat trail sits in the middle", () => {
  assert.equal(trailPath([5]), null);
  const p = trailPath([1, 3, 2], 100, 50, 0)!;
  assert.equal(p.line, "M0 50L50 0L100 25");
  assert.equal(p.area, "M0 50L50 0L100 25L100 50L0 50Z");
  assert.deepEqual(p.last, [100, 25]);
  assert.equal(trailPath([4, 4], 100, 50, 0)!.line, "M0 25L100 25");
});
