// The AI view: the API's answer is read whole or refused, a score is rounded from its text, a model with no closed window says it is waiting,
// and the person's own blocks are counted per table without claiming more than was read.
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  REWARDS_PAGE,
  type AiData,
  contributionByTable,
  contributionText,
  formatScore,
  gaugePosition,
  modelOf,
  parseAiData,
  phaseOf,
  phaseSentence,
  scoredCount,
  skillSeries,
  skillVerdict,
  stepsText,
  windowProgress,
} from "../src/ai-view.ts";
import { modelSet, tableSet } from "../src/table-set.ts";

const win = (window: number, skill: string | null) => ({ window, first_version: 1, model_version: 9, scored_runs: skill ? 40 : 0, brier: skill ? "0.100000" : null, baseline_brier: skill ? "0.200000" : null, skill });
const model = (table_id: number, version: number, frozen: ReturnType<typeof win> | null) => ({ table_id, code: "", version, task_version: 1, k: 4, h: 2, model_hash: "ab".repeat(32), open_window: win(1, null), last_frozen: frozen });
const raw = (height: number, models: unknown[], history: unknown = undefined) => ({ ai: { height, training_start_height: 100, window_blocks: 720, first_scored_height: 720, models }, history });
const data = (height: number, models: unknown[], history?: unknown): AiData => parseAiData(raw(height, models, history))!;

test("the answer is read whole or refused: a wrong shape is null, never half-read", () => {
  assert.equal(parseAiData(null), null);
  assert.equal(parseAiData({ ai: {} }), null);
  assert.equal(parseAiData({ ai: { height: 5, window_blocks: 0, models: [] } }), null, "a window of zero blocks cannot be right");
  assert.equal(parseAiData(raw(5, [{ table_id: "x", version: 1 }])), null);
  const d = data(1_240, [model(1003, 412, win(0, "0.082000"))]);
  assert.equal(d.ai.models[0]!.version, 412);
  assert.equal(d.ai.models[0]!.last_frozen?.skill, "0.082000");
  assert.equal(d.history, null, "no history endpoint: the last closed window only");
});

test("a score is rounded from its text, half away from zero, and unknown stays unknown", () => {
  assert.equal(formatScore("0.653123"), "+0.653");
  assert.equal(formatScore("0.6535"), "+0.654");
  assert.equal(formatScore("-0.120400"), "-0.120");
  assert.equal(formatScore("-0.1205"), "-0.121");
  assert.equal(formatScore("0.000100"), "0.000");
  assert.equal(formatScore("1"), "+1.000");
  assert.equal(formatScore(null), null, "no window, no number");
  assert.equal(formatScore("n/a"), null);
});

test("the verdict is the plain reading against the constant guess", () => {
  assert.equal(skillVerdict("0.250000"), "above");
  assert.equal(skillVerdict("-0.020000"), "below");
  assert.equal(skillVerdict("0.000200"), "level");
  assert.equal(skillVerdict(null), null);
  assert.ok(gaugePosition(0) > 0 && gaugePosition(0) < 1);
  assert.equal(gaugePosition(-9), 0, "clamped to the left edge");
  assert.equal(gaugePosition(9), 1, "clamped to the right edge");
  assert.ok(gaugePosition(0.5) > gaugePosition(0));
});

test("the window follows the chain's rule: it closes when height + 1 is a multiple of its size", () => {
  assert.deepEqual(windowProgress(0, 720), { window: 0, inWindow: 1, of: 720, fraction: 1 / 720, left: 719 });
  const last = windowProgress(719, 720);
  assert.equal(last.inWindow, 720);
  assert.equal(last.left, 0);
  assert.equal(windowProgress(720, 720).window, 1);
  assert.equal(windowProgress(1_240, 720).inWindow, 521);
});

test("a model says where it stands: no model, before training, waiting for the first window, no scored run, scored", () => {
  const waiting = data(1_240, [model(1003, 12, null)]);
  assert.equal(phaseOf(waiting, modelOf(waiting, 1003)), "waiting-first-window");
  assert.equal(phaseOf(waiting, modelOf(waiting, 9001)), "unavailable");
  assert.equal(phaseOf(null, null), "unavailable");
  const early = data(50, [model(1003, 0, null)]);
  assert.equal(phaseOf(early, modelOf(early, 1003)), "before-training");
  assert.match(phaseSentence("before-training", early, null).body, /block 100/);
  const empty = data(1_240, [model(1003, 12, win(0, null))]);
  assert.equal(phaseOf(empty, modelOf(empty, 1003)), "closed-without-runs");
  const scored = data(1_240, [model(1003, 12, win(0, "0.100000")), model(9001, 8, null)]);
  assert.equal(phaseOf(scored, modelOf(scored, 1003)), "scored");
  assert.equal(scoredCount(scored, [1003, 9001, 9004]), 1);
  assert.match(phaseSentence("waiting-first-window", scored, null).title, /Waiting for the first window/);
  assert.doesNotMatch(JSON.stringify([phaseSentence("scored", scored, modelOf(scored, 1003)), phaseSentence("waiting-first-window", scored, null)]), /discover/i, "a score is never called a discovery");
});

test("the skill of closed windows comes from the history when there is one, else from the last closed window", () => {
  const withHistory = data(2_000, [model(1003, 30, win(1, "0.300000"))], { models: [{ table_id: 1003, windows: [win(1, "0.300000"), win(0, "0.100000"), win(2, null)] }], window_blocks: 720, recorded_from_height: 10 });
  assert.deepEqual(skillSeries(withHistory, 1003).map((p) => p.window), [0, 1], "oldest first, a window without a score is left out");
  const without = data(2_000, [model(1003, 30, win(1, "0.300000"))]);
  assert.deepEqual(skillSeries(without, 1003), [{ window: 1, skill: 0.3 }]);
  assert.deepEqual(skillSeries(data(2_000, [model(1003, 3, null)]), 1003), [], "nothing to draw is nothing, not a flat line");
});

test("your blocks are the training steps you gave a table, counted without claiming more than was read", () => {
  assert.equal(contributionByTable(null), null, "rewards not read yet");
  const c = contributionByTable([{ table_id: 1003 }, { table_id: 1003 }, { table_id: 9001 }])!;
  assert.deepEqual(c.get(1003), { blocks: 2, atLeast: false });
  assert.equal(c.get(15001), undefined);
  const full = contributionByTable(Array.from({ length: REWARDS_PAGE }, () => ({ table_id: 1003 })))!;
  assert.equal(full.get(1003)?.atLeast, true, "a full page may hide older blocks");
  assert.match(contributionText(full.get(1003), true), /at least/);
  assert.match(contributionText(undefined, true), /No block of yours/);
  assert.equal(contributionText(undefined, false), "Reading your blocks");
  assert.equal(stepsText(1), "1 training step");
  assert.equal(stepsText(1_284), "1,284 training steps");
});

test("the tables shown are the six launch tables on the mainnet and the API's own list elsewhere", () => {
  const main = tableSet("mainnet", null);
  assert.deepEqual(main.map((t) => t.code), ["ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"]);
  assert.deepEqual(main.map((t) => t.id), [1004, 9001, 9004, 8006, 15001, 23012]);
  assert.equal(tableSet("testnet", null).length, 0, "no mainnet list over a testnet");
  const test12 = tableSet("testnet", data(10, [model(3011, 1, null), model(1002, 1, null)]));
  assert.deepEqual(test12.map((t) => t.id), [1002, 3011]);
});

test("the training-only task is listed as a model only when the API reports it, and is never among the drawn tables", () => {
  const six = data(10, [model(1004, 1, null)]);
  assert.equal(modelSet("mainnet", six).length, 6);
  assert.equal(modelSet("mainnet", null).length, 6);
  const eight = data(10, [model(1003, 1, null), { ...model(8010, 10, null), code: "SPA-10", training_only: true }]);
  const all = modelSet("mainnet", eight);
  assert.equal(all.length, 8);
  assert.deepEqual([all[6]!.code, all[6]!.name, all[6]!.trainingOnly], ["SPA-10", "TESS light-curve vetting", true]);
  assert.deepEqual([all[7]!.id, all[7]!.name, all[7]!.retired], [1003, "Extreme rainfall", true], "a table that left the draw is listed last, as paused");
  assert.equal(tableSet("mainnet", eight).length, 6, "the ribbon keeps the mined tables");
  assert.deepEqual(tableSet("devnet", eight).map((t) => t.id), [1003], "a task that is never drawn is not on the ribbon");
  assert.deepEqual(modelSet("devnet", eight).map((t) => t.id), [1003, 8010]);
});
