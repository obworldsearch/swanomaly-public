// The estimator of the mining guide: the subsidy of a block, the median difficulty, and the averages it gives.
import assert from "node:assert/strict";
import { test } from "node:test";

import { difficultyByTable, estimate, readable, subsidyAt } from "../lib/estimate.ts";

test("the subsidy follows the slow start, then the halvings", () => {
  assert.equal(subsidyAt(0), 7.5);
  assert.equal(subsidyAt(10_800), 8.75);
  assert.equal(subsidyAt(21_600), 10);
  assert.equal(subsidyAt(1_000_000), 5);
  assert.equal(subsidyAt(2_000_000), 2.5);
});

test("the difficulty of a simulation is the middle one of its blocks", () => {
  const m = difficultyByTable([{ table_id: 1, difficulty_bits: "30.00" }, { table_id: 1, difficulty_bits: "50.00" }, { table_id: 1, difficulty_bits: "31.50" }, { table_id: 2, difficulty_bits: "20.00" }]);
  assert.equal(m.get(1), 31.5);
  assert.equal(m.get(2), 20);
});

test("a machine that runs 2^L attempts in 120 seconds is the whole network", () => {
  const e = estimate([{ speed: 2 ** 20 / 120, bits: 20 }], 21_600);
  assert.ok(Math.abs(e.part - 1) < 1e-9);
  assert.ok(Math.abs(e.blocksPerDay - 720) < 1e-6);
  assert.ok(Math.abs(e.sharesPerDay - 720 * 64) < 1e-3);
  assert.ok(Math.abs(e.swnmPerDay - 6480) < 1e-6, "90 % of 7,200 SWNM a day");
});

test("no speed, no simulation, or a wrong speed gives zero", () => {
  assert.equal(estimate([], 1).swnmPerDay, 0);
  assert.equal(estimate([{ speed: 0, bits: 30 }], 1).swnmPerDay, 0);
  assert.equal(estimate([{ speed: -5, bits: 30 }], 1).swnmPerDay, 0);
});

test("figures are readable", () => {
  assert.equal(readable(0), "0");
  assert.equal(readable(0.0001), "under 0.001");
  assert.equal(readable(0.4567), "0.457");
  assert.equal(readable(1234.5), "1,235");
});
