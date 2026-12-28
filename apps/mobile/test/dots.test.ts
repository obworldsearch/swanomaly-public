import assert from "node:assert/strict";
import { test } from "node:test";

import { LEVELS, type SceneKind, cloudOf, draw } from "../src/dots.ts";

const KINDS: SceneKind[] = ["bell", "seal", "chain", "storm", "pay", "cube"];
const FRAME = { width: 375, height: 300, yaw: -0.5, t: 0 };

test("a scene is light enough for a phone: under 900 points, eight paths", () => {
  for (const k of KINDS) {
    const c = cloudOf(k);
    assert.ok(c.dots.length / 5 > 200 && c.dots.length / 5 < 900, `${k} has ${c.dots.length / 5} points`);
    assert.equal(draw(c, FRAME).paths.length, LEVELS * 2);
  }
});

test("the points and the mark are numbers inside the frame, whichever way the scene is turned", () => {
  for (const k of KINDS)
    for (let i = 0; i < 12; i++) {
      const d = draw(cloudOf(k), { ...FRAME, yaw: i * 0.6, t: i });
      assert.ok(!d.paths.join("").includes("NaN"), k);
      assert.ok(d.paths.join("").length > 500, `${k} is nearly empty`);
      assert.ok(d.mark.x > 0 && d.mark.x < FRAME.width && d.mark.y > 0 && d.mark.y < FRAME.height && d.mark.r > 0, `${k} mark ${JSON.stringify(d.mark)}`);
    }
});

test("the same frame is always the same picture", () => {
  assert.deepEqual(draw(cloudOf("bell"), FRAME), draw(cloudOf("bell"), FRAME));
});
