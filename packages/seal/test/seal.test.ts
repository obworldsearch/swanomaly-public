// The Generative Wax Seal: the protocol seed, the §16.8 rules, determinism and snapshots.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";

import { FAMILIES, WAX, outlineRadius, renderSvg, sealParams, sealSeed, shiftLightness } from "../src/index.ts";

const H = "11".repeat(32);

test("the seed is the protocol's tagged hash (same vector as swanomaly-primitives)", () => {
  const hex = Array.from(sealSeed(H), (x) => x.toString(16).padStart(2, "0")).join("");
  assert.equal(hex, "81af40b24bbb0350e42c20ffd690f9d0847a2c4c64bd2a51a9b8f4900000cb2c");
});

test("lobes, irregularity, rosettes and wax follow §16.8", () => {
  for (let i = 0; i < 200; i++) {
    const hash = createHash("sha256").update(String(i)).digest("hex");
    const p = sealParams(hash, i, 1011);
    const seed = Buffer.from(p.seed, "hex");
    assert.equal(p.lobes, 7 + ((seed[0] ?? 0) % 6));
    assert.ok(p.lobes >= 7 && p.lobes <= 12);
    // Outline irregularity at most 6 %: the harmonics never move the radius more than that.
    let worst = 0;
    for (let k = 0; k < 720; k++) {
      const t = (2 * Math.PI * k) / 720;
      const lobe = 0.93 + 0.07 * Math.cos(p.lobes * t);
      worst = Math.max(worst, Math.abs(outlineRadius(p, t) / lobe - 1));
    }
    assert.ok(worst <= 0.06, `irregularity ${worst}`);
    assert.deepEqual(p.irregularity.map(([a]) => a), Array.from(seed.subarray(1, 9)));
    assert.equal(p.rosettes.length, 4);
    for (const r of p.rosettes) assert.ok(r.petals >= 5 && r.petals <= 16 && r.radius >= 180 && r.radius <= 400);
    assert.ok(Math.abs(p.lightnessJitter) <= 40, "lightness jitter at most ±4 %");
    assert.equal(p.group, "earth");
  }
});

test("every family maps to its group's wax", () => {
  assert.equal(FAMILIES.length, 29);
  assert.equal(sealParams(H, 1, 3007).family, "HYD");
  assert.equal(sealParams(H, 1, 29001).family, "ALF");
  assert.equal(sealParams(H, 1, 8001).group, "space");
  assert.throws(() => sealParams(H, 1, 30001));
  assert.throws(() => sealParams("xyz", 1, 1011));
  assert.equal(shiftLightness(WAX.earth, 0), WAX.earth);
  assert.notEqual(shiftLightness(WAX.earth, 40), WAX.earth);
});

test("the same hash always gives the same seal (snapshots)", () => {
  const svg = renderSvg(sealParams(H, 983, 1011));
  assert.equal(svg, renderSvg(sealParams(H, 983, 1011)));
  assert.ok(svg.startsWith("<svg") && svg.includes("983") && svg.includes("ATM"));
  const digest = (s: string) => createHash("sha256").update(s).digest("hex").slice(0, 16);
  const snapshots: Record<string, string> = {
    a: digest(renderSvg(sealParams(H, 983, 1011))),
    b: digest(renderSvg(sealParams("ab".repeat(32), 1, 15002))),
    c: digest(renderSvg(sealParams("0f".repeat(32), 720000, 29001))),
  };
  assert.deepEqual(snapshots, SNAPSHOTS);
});

const SNAPSHOTS: Record<string, string> = { a: "a9edd8bea6e278c1", b: "b37fdbdaeb4a030e", c: "9755ee7d8c986312" };

test("a seal refuses a height that is not a block height (review 2026-12-19, F8)", () => {
  for (const bad of ["</text><img src=x onerror=1>", -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, 2 ** 60]) {
    assert.throws(() => sealParams(H, bad as unknown as number, 1011), Error, String(bad));
  }
});
