import assert from "node:assert/strict";
import test from "node:test";

import type { AiModel, AiWindow } from "@swanomaly/sdk";

import {
  brierText,
  decimal,
  hasScore,
  skillText,
  curveOf,
  drawShare,
  errorShare,
  feedRows,
  firstClose,
  gaugeAt,
  liveSteps,
  networkKind,
  percentText,
  shared,
  skillNumber,
  skillSentence,
  verdictOf,
  windowClock,
  windowSummaries,
} from "../lib/ai.ts";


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


const model = (over: Partial<AiModel> = {}): AiModel => ({
  table_id: 1003, code: "ATM-03", version: 10, task_version: 2, k: 32, h: 8, model_hash: "ab", open_window: null, last_frozen: null, ...over,
});

test("a window closes on the block whose number plus one is a multiple of its size", () => {
  assert.deepEqual(windowClock(0), { closed: 0, done: 1, of: 720, left: 719, closesAt: 719, progress: 1 / 720 });
  assert.equal(windowClock(718).left, 1);
  const at = windowClock(719);
  assert.deepEqual([at.closed, at.done, at.left, at.closesAt], [1, 0, 720, 1439]);
  assert.equal(windowClock(1439).closed, 2);
  assert.equal(windowClock(150, 100).closesAt, 199);
});

test("the first window that can be graded closes at the end of the window holding the first graded block", () => {
  assert.equal(firstClose({ first_scored_height: 720, window_blocks: 720 }), 1439);
  assert.equal(firstClose({ first_scored_height: 1000, window_blocks: 720 }), 1439);
  assert.equal(firstClose({ first_scored_height: 1440, window_blocks: 720 }), 2159);
});

test("skill and error share are unknown, never zero, when nothing was graded", () => {
  assert.equal(skillNumber(win({ scored_runs: 0, skill: null })), null);
  assert.equal(skillNumber(null), null);
  assert.equal(errorShare(win({ scored_runs: 0 })), null);
  assert.equal(errorShare(win({ baseline_brier: "0.000000" })), null);
  assert.ok(Math.abs((errorShare(win()) ?? 0) - 0.9) < 1e-9);
});

test("the gauge puts the constant guess in the middle and keeps a skill past an end on that end", () => {
  assert.equal(gaugeAt(0), 0.5);
  assert.equal(gaugeAt(1), 1);
  assert.equal(gaugeAt(-1), 0);
  assert.equal(gaugeAt(-7), 0);
  assert.equal(gaugeAt(0.5), 0.75);
});

test("a verdict is above, level or below the model's own guess, judged as the page shows it", () => {
  assert.equal(verdictOf(0.12), "above");
  assert.equal(verdictOf(-0.12), "below");
  assert.equal(verdictOf(0.0004), "level");
  assert.equal(percentText(0.1234), "+12.3 %");
  assert.equal(percentText(-0.5), "-50.0 %");
  assert.equal(skillSentence(0.1), "Its error is 10.0 % lower than the constant guess.");
  assert.equal(skillSentence(-0.25), "Its error is 25.0 % higher than the constant guess.");
  assert.equal(skillSentence(0), "Level with the constant guess.");
});

test("a block that arrives after the snapshot is one more training step of its table, and only of its table", () => {
  const ai = { height: 100, training_start_height: 0 };
  const blocks = [
    { height: 103, table_id: 1003 },
    { height: 102, table_id: 9001 },
    { height: 101, table_id: 1003 },
    { height: 100, table_id: 1003 },
  ];
  assert.equal(liveSteps(model(), ai, blocks), 12);
  assert.equal(liveSteps(model({ table_id: 9001 }), ai, blocks), 11);
  assert.equal(liveSteps(model(), { height: 100, training_start_height: 102 }, blocks), 11);
  assert.equal(liveSteps(model(), { height: 100, training_start_height: Number.MAX_SAFE_INTEGER }, blocks), 10);
});

test("a training-only table takes one step with every block, whatever table it was won on", () => {
  const ai = { height: 100, training_start_height: 0 };
  const blocks = [
    { height: 102, table_id: 9001 },
    { height: 101, table_id: 1003 },
    { height: 100, table_id: 1003 },
  ];
  assert.equal(liveSteps(model({ table_id: 8010, training_only: true }), ai, blocks), 12);
});

test("the feed numbers each block's training step from the steps now, counting back", () => {
  const blocks = [
    { height: 5, table_id: 1 },
    { height: 4, table_id: 2 },
    { height: 3, table_id: 1 },
    { height: 2, table_id: 3 },
  ];
  const rows = feedRows(blocks, new Map([[1, 20], [2, 7]]), 3);
  assert.deepEqual(rows.map((r) => r.step), [20, 7, 19, null]);
  assert.equal(feedRows(blocks, new Map([[1, 20]]), 0, 2).length, 2);
});

test("the network is named from the node's chain id, and unknown when the node did not say", () => {
  assert.equal(networkKind({ node: { chain_id: 1 } }), "mainnet");
  assert.equal(networkKind({ node: { chain_id: 2 } }), "testnet");
  assert.equal(networkKind({ node: { chain_id: 3 } }), "devnet");
  assert.equal(networkKind({ node: null }), null);
  assert.equal(networkKind(null), null);
});

test("the learning curve joins the recorded windows and the window the node still holds, oldest first, skipping ungraded ones", () => {
  const history = {
    recorded_from_height: 0,
    persisted: true,
    window_blocks: 720,
    models: [{ table_id: 1003, code: "ATM-03", windows: [win({ window: 2, skill: "0.2" }), win({ window: 1, skill: "0.1" }), win({ window: 3, scored_runs: 0, skill: null })] }],
  };
  const m = model({ last_frozen: win({ window: 3, skill: "0.3" }) });
  assert.deepEqual(curveOf(m, history).map((p) => [p.window, p.skill, p.closesAt]), [[1, 0.1, 1439], [2, 0.2, 2159], [3, 0.3, 2879]]);
  assert.deepEqual(curveOf(m, null).map((p) => p.window), [3]);
  assert.deepEqual(curveOf(model(), null), []);
});

test("a closed window is summed as how many models were graded and how many beat their own guess, never as a ranking", () => {
  const a = model({ last_frozen: win({ window: 1, skill: "0.2" }) });
  const b = model({ table_id: 9001, code: "SWX-01", last_frozen: win({ window: 1, skill: "-0.1" }) });
  const c = model({ table_id: 8006, code: "SPA-06" });
  assert.deepEqual(windowSummaries([a, b, c], null), [{ window: 1, closesAt: 1439, graded: 2, above: 1 }]);
});

test("a figure shared by every model is given, a figure that differs is not", () => {
  assert.equal(shared([32, 32, 32]), 32);
  assert.equal(shared([32, 16]), null);
  assert.equal(shared([]), null);
  assert.equal(drawShare(100, [100, 100, 100, 100, 100, 100, 100]), 1 / 7);
  assert.equal(drawShare(0, [0, 0]), null);
});
