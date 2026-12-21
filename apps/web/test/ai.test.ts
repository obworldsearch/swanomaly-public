// The AI board and the scene of the seven tables: pure logic only. An unknown value is never written as zero, a model that has not been
// scored shows no score, and the windows close on the last block of each run of 720.
import assert from "node:assert/strict";
import { test } from "node:test";

import type { Ai, AiWindow } from "@swanomaly/sdk";

import { aiProgress, errorLabel, isScored, modelSentence, modelView, scoringClock, skillLabel, verdict, windowClose } from "../lib/ai.ts";
import { CELL, CHAIN_KEEP, VIEW, beamPath, cellCenter, nodeIndex, nodePositions, pushBlock } from "../lib/sevenScene.ts";

const win = (runs: number, skill: string): AiWindow => ({ scored_runs: runs, brier: "0.2", baseline_brier: "0.25", skill }) as unknown as AiWindow;

const ai = (height: number, models: Array<Record<string, unknown>>): Ai =>
  ({ height, training_start_height: 0, window_blocks: 720, first_scored_height: 720, models }) as unknown as Ai;

const model = (table_id: number, last: AiWindow | null, open: AiWindow | null = null) => ({ table_id, code: "X", version: 40, task_version: 1, k: 1, h: 1, model_hash: "00", open_window: open, last_frozen: last });

test("a window closes on the last block of each run of 720", () => {
  assert.equal(windowClose(0, 720), 719);
  assert.equal(windowClose(719, 720), 719);
  assert.equal(windowClose(720, 720), 1439);
  assert.equal(windowClose(1000, 720), 1439);
});

test("the clock of the windows counts the blocks left and the windows closed", () => {
  assert.deepEqual(scoringClock(100, 720, 720), { closed: 0, nextClose: 1439, blocksToNext: 1339 });
  assert.deepEqual(scoringClock(1439, 720, 720), { closed: 1, nextClose: 1439, blocksToNext: 0 });
  assert.deepEqual(scoringClock(1440, 720, 720), { closed: 1, nextClose: 2159, blocksToNext: 719 });
  assert.deepEqual(scoringClock(2159, 720, 720), { closed: 2, nextClose: 2159, blocksToNext: 0 });
});

test("progress is unknown without the API, waiting before any score, scored after one", () => {
  assert.equal(aiProgress(null).state, "unknown");
  assert.equal(aiProgress(null).height, null);
  const waiting = aiProgress(ai(100, [model(1003, null)]));
  assert.equal(waiting.state, "waiting");
  assert.equal(waiting.firstClose, 1439);
  assert.equal(waiting.blocksToFirstClose, 1339);
  assert.equal(aiProgress(ai(5000, [model(1003, null)])).blocksToFirstClose, 0);
  const scored = aiProgress(ai(1500, [model(1003, win(120, "0.08")), model(1004, null)]));
  assert.equal(scored.state, "scored");
  assert.equal(scored.modelsScored, 1);
  assert.equal(scored.models, 2);
});

test("a skill is read as a signed percentage, and a window with no run has none", () => {
  assert.equal(skillLabel(win(10, "0.124")), "+12.4 %");
  assert.equal(skillLabel(win(10, "-0.03")), "-3.0 %");
  assert.equal(skillLabel(win(0, "0.5")), null);
  assert.equal(skillLabel(null), null);
  assert.equal(isScored(win(0, "0.5")), false);
  assert.equal(verdict(win(10, "0.1")), "better");
  assert.equal(verdict(win(10, "0")), "level");
  assert.equal(verdict(win(10, "-0.1")), "worse");
  assert.equal(verdict(null), "none");
  assert.equal(errorLabel("0.123456"), "0.1235");
  assert.equal(errorLabel(null), null);
});

test("a model the API does not list is unknown, never scoreless", () => {
  assert.equal(modelView("ATM-03", 1003, null).phase, "unknown");
  assert.equal(modelView("ATM-03", 1003, ai(10, [])).phase, "unknown");
  assert.equal(modelView("ATM-03", 1003, ai(10, [model(1003, null)])).phase, "waiting");
  assert.equal(modelView("ATM-03", 1003, ai(900, [model(1003, null, win(5, "0.01"))])).phase, "open");
  const closed = modelView("ATM-03", 1003, ai(2000, [model(1003, win(40, "-0.02"))]));
  assert.equal(closed.phase, "closed");
  assert.match(modelSentence(closed), /not better than the constant guess/);
  assert.match(modelSentence(modelView("ATM-03", 1003, null)), /Not reachable/);
});

test("the scene keeps a short chain, newest first, and ignores a height it already has", () => {
  let chain: Array<{ height: number; tableId: number }> = [];
  for (let h = 1; h <= CHAIN_KEEP + 5; h++) chain = pushBlock(chain, { height: h, tableId: 1003 });
  assert.equal(chain.length, CHAIN_KEEP);
  assert.equal(chain[0]!.height, CHAIN_KEEP + 5);
  assert.equal(pushBlock(chain, { height: 3, tableId: 1004 }).length, CHAIN_KEEP);
  assert.equal(pushBlock(chain, { height: 3, tableId: 1004 })[0]!.height, CHAIN_KEEP + 5);
});

test("the seven tables sit inside both frames, and the beam ends on the newest block", () => {
  for (const layout of ["wide", "tall"] as const) {
    const pts = nodePositions(layout);
    assert.equal(pts.length, 7);
    for (const p of pts) assert.ok(p.x > 0 && p.x < VIEW[layout].w && p.y > 0 && p.y < VIEW[layout].h);
    const head = cellCenter(layout, 0);
    assert.ok(beamPath(layout, pts[0]!).endsWith(`${Math.round(head.x * 10) / 10} ${Math.round((head.y - 18) * 10) / 10}`));
    // the oldest block of the chain still sits inside the frame
    assert.ok(cellCenter(layout, CHAIN_KEEP - 1).x - CELL[layout].size / 2 > 0);
  }
  assert.equal(nodeIndex([1003, 1004], 1004), 1);
  assert.equal(nodeIndex([1003, 1004], 7), -1);
});
