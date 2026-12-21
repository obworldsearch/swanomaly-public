import assert from "node:assert/strict";
import { test } from "node:test";

import { blocksText, bornThrough, bucketBlocks, dotRadius, fieldPlan, ofTotal, pointsThrough, spacing, sunflower } from "../lib/net-history.ts";
import { networkOfAddress, networkOfPrefix } from "../lib/net-name.ts";

const roles = (miners: number, share_holders: number, senders: number, recipients: number) => ({ miners, share_holders, senders, recipients });
/** Three buckets: 4 addresses (2 winners, 2 share holders), 3 (1 sender, 2 recipients), 1 (a winner). */
const SERIES = [
  { height: 9, total: 4, new: 4, born: roles(2, 2, 0, 0) },
  { height: 19, total: 7, new: 3, born: roles(0, 0, 1, 2) },
  { height: 29, total: 8, new: 1, born: roles(1, 0, 0, 0) },
];

test("one point per address while there are few, each with the role and the bucket that revealed it", () => {
  const plan = fieldPlan(SERIES, 100);
  assert.equal(plan.total, 8);
  assert.equal(plan.per, 1);
  assert.equal(plan.count, 8);
  assert.deepEqual([...plan.role], [0, 0, 1, 1, 2, 3, 3, 0]);
  assert.deepEqual([...plan.bucket], [0, 0, 0, 0, 1, 1, 1, 2]);
});

test("beyond the cap one point stands for several addresses and the count still covers the total", () => {
  const big = [{ height: 99, total: 100_000, new: 100_000, born: roles(40_000, 30_000, 20_000, 10_000) }];
  const plan = fieldPlan(big, 12_000);
  assert.equal(plan.per, 9);
  assert.equal(plan.count, Math.ceil(100_000 / 9));
  assert.ok(plan.count * plan.per >= 100_000 && (plan.count - 1) * plan.per < 100_000);
  const share = (r: number) => [...plan.role].filter((x) => x === r).length * plan.per;
  // Roles stay proportional to the counts the API gave (within one group of nine).
  assert.ok(Math.abs(share(0) - 40_000) <= 9);
  assert.ok(Math.abs(share(3) - 10_000) <= 9);
});

test("an empty series is an empty plan, not a crash", () => {
  const plan = fieldPlan([], 100);
  assert.deepEqual([plan.total, plan.count], [0, 0]);
  assert.equal(pointsThrough(plan, 5), 0);
});

test("points revealed through a bucket", () => {
  const plan = fieldPlan(SERIES, 100);
  assert.deepEqual([0, 1, 2].map((b) => pointsThrough(plan, b)), [4, 7, 8]);
  assert.equal(pointsThrough(plan, 99), 8);
});

test("born roles add up to the total through each bucket", () => {
  for (const [i, s] of SERIES.entries()) {
    const b = bornThrough(SERIES, i);
    assert.equal(b.miners + b.share_holders + b.senders + b.recipients, s.total);
  }
});

test("the sunflower keeps every point inside the disc and apart from its neighbours at any size", () => {
  for (const n of [1, 10, 500, 20_000]) {
    let nearest = Infinity;
    const pts = Array.from({ length: Math.min(n, 400) }, (_, j) => sunflower(j, n));
    for (const [x, y] of pts) assert.ok(Math.hypot(x, y) <= 1);
    for (let i = 0; i < pts.length; i++) for (let k = i + 1; k < pts.length; k++) nearest = Math.min(nearest, Math.hypot(pts[i]![0] - pts[k]![0], pts[i]![1] - pts[k]![1]));
    if (pts.length > 1) assert.ok(nearest > 0.35 * spacing(n, 1), `n=${n}: nearest ${nearest}`);
  }
});

test("dot size is capped at both ends", () => {
  assert.equal(dotRadius(10, 200, 1, 9), 9);
  assert.equal(dotRadius(1_000_000, 200, 1, 9), 1);
  assert.ok(dotRadius(2_000, 200, 1, 9) > 1 && dotRadius(2_000, 200, 1, 9) < 9);
});

test("a bucket's block range and its words", () => {
  assert.deepEqual(bucketBlocks(0, SERIES), { from: 0, to: 9 });
  assert.deepEqual(bucketBlocks(2, SERIES), { from: 20, to: 29 });
  assert.equal(blocksText({ from: 20, to: 29 }), "blocks 20 to 29");
  assert.equal(blocksText({ from: 4, to: 4 }), "block 4");
  assert.equal(blocksText({ from: 1200, to: 1999 }), "blocks 1,200 to 1,999");
});

test("share of the total with one decimal, never above 100", () => {
  assert.equal(ofTotal(758, 2105), "36.0 %");
  assert.equal(ofTotal(1, 3), "33.3 %");
  assert.equal(ofTotal(5, 5), "100.0 %");
  assert.equal(ofTotal(5, 0), "");
});

test("the network of a prefix or an address", () => {
  assert.equal(networkOfPrefix("tswnm")?.label, "Testnet");
  assert.equal(networkOfPrefix("swnm")?.id, "mainnet");
  assert.equal(networkOfAddress("tswnm1q9abc")?.id, "testnet");
  assert.equal(networkOfAddress("swnm1q9abc")?.id, "mainnet");
  assert.equal(networkOfAddress("dswnm1q9abc")?.id, "devnet");
  assert.equal(networkOfAddress("bc1qxyz"), null);
  assert.equal(networkOfAddress(null), null);
});
