import assert from "node:assert/strict";
import test from "node:test";

import type { AiModel, AiWindow } from "@swanomaly/sdk";

import { brierText, decimal, hasScore, skillText } from "../lib/ai.ts";

const win = (over: Partial<AiWindow> = {}): AiWindow => ({
  window: 1,
  first_version: 1,
  model_version: 0,
  scored_runs: 8,
  brier: "0.081000",
  baseline_brier: "0.090000",
  skill: "0.100000",
  ...over,
});

test("a skill is a signed percentage against the baseline", () => {
  assert.equal(skillText(win()), "+10.0 %");
  assert.equal(skillText(win({ skill: "-0.250000" })), "-25.0 %");
  assert.equal(skillText(win({ skill: "0.000000" })), "0.0 %");
});

test("a window with no scored run is shown as not scored, never as zero", () => {
  assert.equal(skillText(win({ scored_runs: 0, skill: null })), "Not scored yet");
  assert.equal(skillText(null), "Not scored yet");
  assert.equal(brierText(null), "-");
  assert.equal(brierText("0.081234"), "0.0812");
});

test("decimal reads the API strings and refuses anything else", () => {
  assert.equal(decimal("0.5"), 0.5);
  assert.equal(decimal(undefined), null);
  assert.equal(decimal("nope"), null);
});

test("a model counts as scored when one of its windows has runs", () => {
  const model = (open: AiWindow | null, frozen: AiWindow | null): AiModel => ({
    table_id: 8002, code: "SPA-02", version: 5, task_version: 1, k: 32, h: 8, model_hash: "ab", open_window: open, last_frozen: frozen,
  });
  assert.equal(hasScore(model(null, null)), false);
  assert.equal(hasScore(model(win({ scored_runs: 0 }), null)), false);
  assert.equal(hasScore(model(win(), null)), true);
  assert.equal(hasScore(model(null, win())), true);
});
