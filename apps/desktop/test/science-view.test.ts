// The Science screen's sentences and sums: volunteer work is never worded as paid mining.
import assert from "node:assert/strict";
import { test } from "node:test";

import type { ScienceView } from "../src/commands.ts";
import { SCIENCE_NOTICE, gainText, measured, stateLabel, stateTone, trafficToday } from "../src/science-view.ts";

const HISTORY: ScienceView["history"] = { accepted: 0, refused: 0, candidates: 0, tasks: {}, entries: [], day: 20_000, day_bytes: 1_500, total_bytes: 9_000, collective: null, measured: {} };

test("the notice says voluntary and unpaid", () => {
  assert.match(SCIENCE_NOTICE, /Voluntary and unpaid/);
  assert.match(SCIENCE_NOTICE, /not mining/);
});

test("nothing measured by the server is unknown, not zero", () => {
  assert.equal(measured(HISTORY), null);
});

test("the measures of the processor and the graphics card add up", () => {
  const one = { units: 2, accepted: 1, refused: 1, champions: 1, tasks: { storm: { units: 2, accepted: 1, champions: 1, gain_ppm: 250 } } };
  assert.deepEqual(measured({ ...HISTORY, measured: { processor: one, "graphics card": one } }), { units: 4, accepted: 2, refused: 2, champions: 2, gainPpm: 500 });
  assert.equal(gainText(500), "0.0500 %");
});

test("traffic of another day does not count for today", () => {
  assert.equal(trafficToday(HISTORY, 20_000 * 86_400_000 + 5), 1_500);
  assert.equal(trafficToday(HISTORY, 20_001 * 86_400_000), 0);
});

test("only computing is shown as live", () => {
  assert.equal(stateTone("computing"), "live");
  assert.equal(stateTone("paused"), "neutral");
  assert.equal(stateLabel("unreachable"), "Server unreachable");
});
