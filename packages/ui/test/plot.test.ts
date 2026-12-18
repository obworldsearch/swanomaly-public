import assert from "node:assert/strict";
import { test } from "node:test";

import { PLOT_HEIGHT, PLOT_WIDTH, path, scale, zones } from "../src/plot.ts";

const points = [
  { x: 0, y: 0 },
  { x: 10, y: 5 },
  { x: 20, y: 5 },
];

test("one scale for every series, counts from zero", () => {
  const s = scale([points, [{ x: 40, y: 10 }]], true)!;
  assert.deepEqual([s.xMin, s.xMax, s.yMin, s.yMax], [0, 40, 0, 10]);
  assert.equal(s.x(40), PLOT_WIDTH);
  assert.equal(s.y(0), PLOT_HEIGHT - 1);
  assert.equal(scale([[]], true), null);
  assert.equal(scale([[{ x: 3, y: 4 }]], false)!.x(3), PLOT_WIDTH / 2);
});

test("a count is drawn in steps and the hover zones cover the plot", () => {
  const s = scale([points], true)!;
  assert.equal(path(points, s, true), "M0 159H300V8H600V8");
  assert.equal(path(points, s, false), "M0 159L300 8L600 8");
  const z = zones(points, s);
  assert.deepEqual(z.map((v) => [v.x, v.width]), [[0, 150], [150, 300], [450, 150]]);
});
