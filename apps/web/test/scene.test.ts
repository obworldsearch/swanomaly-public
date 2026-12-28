// The groups of families and the live figures: pure logic only (the 3D scenes are checked in the browser).
import assert from "node:assert/strict";
import { test } from "node:test";

import { FAMILIES, GROUP_NAMES } from "@swanomaly/ui";

import { FAMILY_GROUPS, GROUP_ORDER, GROUP_SHORT, GROUP_TOKEN, figure, groupOfTable, tick } from "../lib/scene.ts";

test("the scene's family list is the protocol's: 29 families in 8 groups, same order and names", () => {
  assert.equal(FAMILY_GROUPS.length, FAMILIES.length);
  FAMILIES.forEach((f, i) => assert.equal(FAMILY_GROUPS[i], f.group, `${f.code}`));
  assert.deepEqual([...GROUP_ORDER], Object.keys(GROUP_NAMES));
  for (const g of GROUP_ORDER) {
    assert.ok(GROUP_TOKEN[g].startsWith("--theme-family-"), g);
    assert.ok(GROUP_SHORT[g].length > 0, g);
  }
});

test("a table id maps to its group; the genesis block and unknown ids map to none", () => {
  assert.equal(groupOfTable(1003), "earth");
  assert.equal(groupOfTable(4001), "water");
  assert.equal(groupOfTable(14001), "infrastructure");
  assert.equal(groupOfTable(23012), "science");
  assert.equal(groupOfTable(0), null);
  assert.equal(groupOfTable(999), null);
  assert.equal(groupOfTable(99_000), null);
  assert.equal(groupOfTable(Number.NaN), null);
});

test("unknown figures are shown as Unknown, never as 0", () => {
  assert.equal(figure(null), "Unknown");
  assert.equal(figure(undefined), "Unknown");
  assert.equal(figure(Number.NaN), "Unknown");
  assert.equal(figure(0), "0");
  assert.equal(figure(12_345), "12,345");
  assert.equal(tick(0, 100, 0), 0);
  assert.equal(tick(0, 100, 1), 100);
  assert.ok(tick(0, 100, 0.3) > 30, "the count-up eases out");
});
