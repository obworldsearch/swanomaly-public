import assert from "node:assert/strict";
import { test } from "node:test";

import { day, running } from "../lib/contribution.ts";

const D = 86_400;
const counts = (d: number, shares: number, candidates = 0) => ({
  day: d * D,
  shares_archived: shares,
  share_batches_used: 0,
  candidates,
  confirmed: 0,
});

test("a running total keeps its value on days without a count, up to the export day", () => {
  const c = { days: [counts(10, 4), counts(12, 6, 1)], as_of: 13 * D + 500 };
  assert.deepEqual(
    running(c, "shares_archived").map((p) => [p.x / D, p.y]),
    [[10, 4], [11, 4], [12, 10], [13, 10]],
  );
  assert.deepEqual(running(c, "candidates").map((p) => p.y), [0, 0, 1, 1]);
  assert.deepEqual(running({ days: [], as_of: 1 }, "confirmed"), []);
  assert.equal(day(0), "1970-01-01");
});
