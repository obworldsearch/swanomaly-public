// The models a chain has: the mined tables always, the training-only task only when the API reports it, and counts that follow.
import assert from "node:assert/strict";
import { test } from "node:test";

import { launchIntro, launchLearns } from "../lib/ai-tables.ts";

test("without a training-only task there are seven models", () => {
  const listed = launchLearns([]);
  assert.equal(listed.length, 7);
  assert.match(launchIntro(listed), /^On the mainnet the seven models do not learn from simulations/);
});

test("with the reported task there are eight models, seven of them mined", () => {
  const listed = launchLearns(["SPA-10"]);
  assert.equal(listed.length, 8);
  assert.match(launchIntro(listed), /the eight models \(seven mined tables and one training-only task\) do not learn/);
});
