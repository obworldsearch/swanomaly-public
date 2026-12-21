import assert from "node:assert/strict";
import { test } from "node:test";

import { equalWeights } from "../lib/activity.ts";

const table = (table_id: string, weight: number | undefined, status = "active") => ({ table_id, status, weight }) as never;

test("equalWeights: true only when two or more active tables share one positive weight", () => {
  assert.equal(equalWeights([table("A", 1), table("B", 1), table("C", 1)]), true);
  assert.equal(equalWeights([table("A", 1), table("B", 2)]), false);
  assert.equal(equalWeights([table("A", 1)]), false);
  assert.equal(equalWeights([]), false);
});

test("equalWeights: an unknown or zero weight is never equal, and inactive tables are ignored", () => {
  assert.equal(equalWeights([table("A", undefined), table("B", undefined)]), false);
  assert.equal(equalWeights([table("A", 0), table("B", 0)]), false);
  assert.equal(equalWeights([table("A", 1), table("B", 1), table("C", 5, "retired")]), true);
});
