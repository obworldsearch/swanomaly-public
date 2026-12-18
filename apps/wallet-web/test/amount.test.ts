import assert from "node:assert/strict";
import { test } from "node:test";

import { parseSwnm, plainSwnm } from "../lib/amount.ts";

test("amounts parse to exact cygnets", () => {
  assert.equal(parseSwnm("1"), 100_000_000n);
  assert.equal(parseSwnm(" 12.5 "), 1_250_000_000n);
  assert.equal(parseSwnm("0,00000001"), 1n);
  assert.equal(parseSwnm("0.1"), 10_000_000n);
  assert.equal(parseSwnm("20000000"), 2_000_000_000_000_000n);
  for (const bad of ["", "0", "0.000000001", "-1", "1e3", "1.2.3", "abc", ".5", "1."]) assert.equal(parseSwnm(bad), null, bad);
});

test("cygnets print back without loss", () => {
  for (const s of [1n, 10_000_000n, 1_250_000_000n, 123_456_789n]) assert.equal(parseSwnm(plainSwnm(s)), s);
  assert.equal(plainSwnm(500_000_000n), "5");
});
