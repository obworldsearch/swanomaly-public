// The chart geometry: scales, paths and the unknown cases.
import assert from "node:assert/strict";
import { test } from "node:test";

import { areaPath, bars, barsPath, H, linePath, probeAt, scaleOf, W, zones } from "../lib/plot.ts";

const pts = [
  { x: 0, y: 10 },
  { x: 1, y: 20 },
  { x: 2, y: 15 },
];

test("a series is scaled into the box, highest value near the top, lowest at the floor", () => {
  const s = scaleOf(pts, false)!;
  assert.equal(s.x(0), 0);
  assert.equal(s.x(2), W);
  assert.ok(s.y(20) < s.y(10));
  assert.ok(s.y(10) <= H);
  assert.equal(scaleOf([], false), null);
});

test("counts start at zero; a flat series sits in the middle instead of dividing by zero", () => {
  assert.equal(scaleOf(pts, true)!.yMin, 0);
  const flat = scaleOf([{ x: 5, y: 3 }, { x: 6, y: 3 }], false)!;
  assert.equal(flat.y(3), H / 2);
  const zeros = scaleOf([{ x: 5, y: 0 }, { x: 6, y: 0 }], true)!;
  assert.ok(zeros.y(0) > H - 4, "a count that is zero sits on the floor");
  const one = scaleOf([{ x: 5, y: 3 }], false)!;
  assert.equal(one.x(5), W / 2);
  assert.ok(Number.isFinite(one.y(3)));
});

test("a line is straight segments, a count is steps, and the area closes down to the floor", () => {
  const s = scaleOf(pts, false)!;
  assert.match(linePath(pts, s, false), /^M[\d.]+ [\d.]+L/);
  assert.match(linePath(pts, s, true), /^M[\d.]+ [\d.]+H[\d.]+V/);
  assert.match(areaPath(pts, s, false), new RegExp(`L${W} ${H}L0 ${H}Z$`));
  assert.equal(areaPath([], s, false), "");
});

test("bars share the width and never vanish, and the hover zones cover the whole width", () => {
  const s = scaleOf(pts, true)!;
  const b = bars(pts, s);
  assert.equal(b.length, 3);
  assert.ok(b.every((x) => x.w > 0 && x.h >= 1));
  const z = zones(pts, s, true);
  assert.equal(z[0]!.x, 0);
  assert.ok(Math.abs(z.reduce((n, q) => n + q.width, 0) - W) < 0.1);
  const zl = zones(pts, scaleOf(pts, false)!, false);
  assert.equal(zl[0]!.x, 0);
  assert.equal(zl[2]!.x + zl[2]!.width, W);
});

test("all bars are one path, and the probe positions are percentages in order", () => {
  const s = scaleOf(pts, true)!;
  assert.equal((barsPath(pts, s).match(/M/g) ?? []).length, 3);
  const at = probeAt(pts, s, true);
  assert.deepEqual([...at].sort((a, b) => a - b), at);
  assert.ok(at.every((p) => p > 0 && p < 100));
});
