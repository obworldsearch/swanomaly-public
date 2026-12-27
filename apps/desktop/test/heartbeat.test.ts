// The maths of the hashrate heartbeat: samples, smoothing, scale, trace, share ticks and the text alternative.
import assert from "node:assert/strict";
import { test } from "node:test";

import { WINDOW_MS, currentRate, describeTrace, niceMax, pushSample, rateParts, shareTicks, smooth, trace, trendOf, type Sample } from "../src/heartbeat.ts";

const at = (t: number, rate: number, shares = 0): Sample => ({ t, rate, shares });
const run = (n: number, f: (i: number) => number, shares: (i: number) => number = () => 0): Sample[] => Array.from({ length: n }, (_, i) => at(i * 1000, f(i), shares(i)));

test("samples are appended, old ones leave with the window, bad ones are ignored", () => {
  let buf: Sample[] = [];
  for (let i = 0; i < 200; i++) buf = pushSample(buf, at(i * 1000, 100));
  assert.ok(buf.length < 100, `${buf.length} samples kept`);
  assert.equal(buf.at(-1)!.t, 199_000);
  assert.ok(buf[0]!.t >= 199_000 - WINDOW_MS - 6_000);
  assert.equal(pushSample(buf, at(10, 5)).length, buf.length, "older than the newest");
  assert.equal(pushSample(buf, at(300_000, Number.NaN)).length, buf.length);
  assert.equal(pushSample(buf, at(300_000, -1)).length, buf.length);
});

test("smoothing keeps the first value and follows a step gradually", () => {
  assert.deepEqual(smooth([10, 10, 10]), [10, 10, 10]);
  const s = smooth([0, 100, 100, 100], 0.5);
  assert.deepEqual(s, [0, 50, 75, 87.5]);
  assert.deepEqual(smooth([]), []);
});

test("the top of the plot is a round number above the largest value, never zero", () => {
  assert.equal(niceMax(0), 1);
  assert.equal(niceMax(Number.NaN), 1);
  assert.equal(niceMax(48_200), 60_000);
  assert.equal(niceMax(100), 150);
  assert.equal(niceMax(9_000_000), 15_000_000);
  for (const v of [1, 7, 123, 48_200, 3_200_000]) assert.ok(niceMax(v) >= v * 1.12, `${v}`);
});

test("the trace maps time to x and rate to y, newest at the right edge", () => {
  const samples = run(91, () => 500);
  const now = 90_000;
  const p = trace(samples, now, 900, 100, 10, 1000);
  assert.equal(p.points.length, 91);
  assert.equal(p.points[0]![0], 0);
  assert.equal(p.head![0], 900);
  assert.equal(p.max, 1000);
  assert.equal(p.head![1], 50, "half the ceiling is the middle of the plot");
  const flat = trace(run(10, () => 0), 9_000, 900, 100, 10, 1000);
  assert.equal(flat.head![1], 90, "zero sits on the bottom padding");
  assert.deepEqual(trace([], 0, 100, 50).points, []);
  // A later `now` glides the same points to the left.
  const later = trace(samples, now + 1000, 900, 100, 10, 1000);
  assert.ok(Math.abs(later.head![0] - (900 - 10)) < 1e-9);
});

test("share ticks are the moments the share count went up", () => {
  const s = run(6, () => 10, (i) => (i < 2 ? 0 : i < 4 ? 1 : 3));
  assert.deepEqual(shareTicks(s), [2000, 4000]);
  assert.deepEqual(shareTicks([]), []);
});

test("the trend compares the start and the end of the window with a 10 % margin", () => {
  assert.equal(trendOf(run(3, () => 1)), "collecting");
  assert.equal(trendOf(run(30, () => 100)), "steady");
  assert.equal(trendOf(run(30, (i) => 100 + i * 5)), "rising");
  assert.equal(trendOf(run(30, (i) => 200 - i * 5)), "falling");
  assert.equal(trendOf(run(30, (i) => 100 + (i % 2) * 4)), "steady");
});

test("the text alternative says what the trace shows, and that a stopped miner shows nothing", () => {
  assert.match(describeTrace([], false), /not running/);
  assert.match(describeTrace([], true), /collecting the first samples/);
  assert.match(describeTrace(run(3, () => 1_500), true), /1\.5 kH\/s, collecting more samples/);
  assert.match(describeTrace(run(31, () => 48_200), true), /last 30 seconds: steady at 48\.2 kH\/s/);
  assert.match(describeTrace(run(31, (i) => 1000 + i * 100), true), /rising to 4 kH\/s/);
});

test("a rate that is not being measured is unknown, never 0", () => {
  assert.equal(currentRate(false, 5), null);
  assert.equal(currentRate(true, undefined), null);
  assert.equal(currentRate(true, Number.NaN), null);
  assert.equal(currentRate(true, 0), 0, "a table with no engine here is a real 0");
  assert.equal(currentRate(true, 0, true), null, "no batch of the mined table has finished yet: unknown, not 0");
  assert.equal(currentRate(true, 200, true), 200);
  assert.equal(rateParts(null), null);
  assert.deepEqual(rateParts(48_200), { figure: "48.2", unit: "kH/s" });
  assert.deepEqual(rateParts(12), { figure: "12", unit: "H/s" });
});
