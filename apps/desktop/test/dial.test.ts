// The astrolabe dial grows with the rate instead of saturating at 100,000 attempts per second.
import assert from "node:assert/strict";
import { test } from "node:test";

import { MAX_DECADES, MIN_DECADES, PILE_MAX, decadeLabel, dialAngle, dialDecades, labelledDecades } from "../src/dial.ts";

test("up to 100,000 attempts per second the dial keeps its five decades", () => {
  for (const rate of [0, 1, 144, 99_999, 100_000]) assert.equal(dialDecades(rate), MIN_DECADES);
});

test("above 100,000 the scale grows by one decade per power of ten", () => {
  assert.equal(dialDecades(100_001), 6);
  assert.equal(dialDecades(1_000_000), 6);
  assert.equal(dialDecades(1_000_001), 7);
  assert.equal(dialDecades(2_500_000_000), 10);
});

test("the scale stops at 10^12 and bad numbers do not break it", () => {
  assert.equal(dialDecades(1e15), MAX_DECADES);
  assert.equal(dialDecades(Number.NaN), MIN_DECADES);
  assert.equal(dialDecades(Number.POSITIVE_INFINITY), MIN_DECADES);
  assert.equal(dialAngle(1e15, MAX_DECADES), 135);
  assert.equal(dialAngle(Number.NaN, 5), -135);
});

test("the needle no longer sits at the end for 250,000 attempts per second", () => {
  const rate = 250_000;
  const old = dialAngle(rate, MIN_DECADES);
  const now = dialAngle(rate, dialDecades(rate));
  assert.equal(old, 135);
  assert.ok(now < 135 && now > 90, `angle ${now}`);
});

test("the angle is logarithmic: each decade is the same arc", () => {
  const d = 7;
  const arc = 270 / d;
  for (const v of [1, 10, 1000, 1e6]) assert.ok(Math.abs(dialAngle(v * 10, d) - dialAngle(v, d) - arc) < 1e-9);
  assert.equal(dialAngle(1, d), -135);
  assert.equal(dialAngle(1e7, d), 135);
});

test("decade labels use superscripts, several digits included", () => {
  assert.deepEqual([0, 1, 2, 5, 9, 10, 12].map(decadeLabel), ["1", "10", "10²", "10⁵", "10⁹", "10¹⁰", "10¹²"]);
});

test("every decade is numbered up to 7 decades, then every other one plus the last", () => {
  assert.deepEqual(labelledDecades(5), [0, 1, 2, 3, 4, 5]);
  assert.deepEqual(labelledDecades(8), [0, 2, 4, 6, 8]);
  assert.deepEqual(labelledDecades(9), [0, 2, 4, 6, 8, 9]);
});

test("the share pile draws a handful of cards, not a crowd", () => {
  assert.ok(PILE_MAX >= 1 && PILE_MAX <= 6);
});
