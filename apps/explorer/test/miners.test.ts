import assert from "node:assert/strict";
import { test } from "node:test";

import { percent, tally } from "../lib/miners.ts";

test("one winner takes every block", () => {
  const rows = tally([1, 2, 3].map((height) => ({ height, miner: "a" })));
  assert.deepEqual(rows, [{ address: "a", blocks: 3, permille: 1000, latest: 3 }]);
});

test("winners are ordered by blocks, then by the most recent block, then by address", () => {
  const rows = tally([
    { height: 1, miner: "b" },
    { height: 2, miner: "a" },
    { height: 3, miner: "c" },
    { height: 4, miner: "c" },
    { height: 5, miner: "b" },
  ]);
  assert.deepEqual(rows.map((r) => [r.address, r.blocks]), [["b", 2], ["c", 2], ["a", 1]]);
  assert.equal(rows[0]?.latest, 5);
  assert.equal(rows[2]?.permille, 200);
});

test("no block, no winner", () => {
  assert.deepEqual(tally([]), []);
});

test("percent from tenths", () => {
  assert.equal(percent(1000), "100.0 %");
  assert.equal(percent(375), "37.5 %");
  assert.equal(percent(0), "0.0 %");
});

test("the genesis block is not a win", () => {
  const rows = tally([{ height: 0, miner: "nobody" }, { height: 1, miner: "a" }]);
  assert.deepEqual(rows.map((r) => [r.address, r.blocks, r.permille]), [["a", 1, 1000]]);
});
