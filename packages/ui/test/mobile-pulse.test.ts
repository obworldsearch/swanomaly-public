// The network pulse card of the mobile wallet: every sentence comes from API fields, a missing field stays missing.
import assert from "node:assert/strict";
import { test } from "node:test";

import { ADDRESS_NOTE, type PulseHistory, type PulseNetwork, pulseModel, sparkPath, spanText } from "../src/index.ts";

const network: PulseNetwork = { height: 2_000, window_blocks: 120, mean_block_time_ms: 3_040, addresses_seen: 412 };
const history = (over: Partial<PulseHistory> = {}): PulseHistory => ({
  height: 2_000,
  tip: 2_000,
  complete: true,
  total: 412,
  last_day: { blocks: 800, seconds: 86_400, new: 37 },
  points: [
    { height: 500, timestamp: 1, total: 100 },
    { height: 1_000, timestamp: 2, total: 250 },
    { height: 2_000, timestamp: 3, total: 412 },
  ],
  ...over,
});

test("nothing read yet: no figure is invented", () => {
  const m = pulseModel({ height: null, network: null, history: null });
  assert.equal(m.height, null);
  assert.equal(m.heightText, "Not read yet");
  assert.equal(m.blockTime, null);
  assert.equal(m.addresses, null);
  assert.equal(m.newRecently, null);
  assert.equal(m.series, null);
  assert.equal(m.state, "waiting");
});

test("the tip is the newest of the three sources, and an unreachable answer is 'unavailable'", () => {
  assert.equal(pulseModel({ height: 2_005, network, history: history() }).height, 2_005);
  assert.equal(pulseModel({ height: 1_990, network, history: null }).height, 2_000);
  assert.equal(pulseModel({ height: 1_990, network: null, history: null }, true).state, "unavailable");
  assert.equal(pulseModel({ height: 1_990, network: null, history: null }).heightText, "1,990");
});

test("block time needs a real mean over at least two blocks", () => {
  assert.equal(pulseModel({ height: 1, network, history: null }).blockTime?.text, "About 3.0 s between blocks, over the last 120 blocks");
  assert.equal(pulseModel({ height: 1, network: { ...network, mean_block_time_ms: 0 }, history: null }).blockTime, null);
  assert.equal(pulseModel({ height: 1, network: { ...network, window_blocks: 1 }, history: null }).blockTime, null);
  assert.equal(pulseModel({ height: 1, network: { ...network, mean_block_time_ms: 42_000 }, history: null }).blockTime?.text, "About 42 s between blocks, over the last 120 blocks");
});

test("addresses: the history wins, the network figure is the fallback, and the note says what is counted", () => {
  const full = pulseModel({ height: 2_000, network, history: history({ total: 413 }) });
  assert.equal(full.addresses?.total, 413);
  assert.equal(full.addresses?.note, ADDRESS_NOTE);
  assert.match(ADDRESS_NOTE, /not a count of people/);
  assert.equal(full.addresses?.partial, false);
  assert.equal(full.state, "live");
  const fallback = pulseModel({ height: 2_000, network, history: null });
  assert.equal(fallback.addresses?.total, 412);
  assert.equal(fallback.addresses?.throughHeight, null);
  assert.equal(fallback.series, null);
});

test("an unfinished first scan says so, with the heights it is exact through", () => {
  const m = pulseModel({ height: 5_000, network, history: history({ complete: false, height: 1_200, tip: 5_000, total: 99 }) });
  assert.equal(m.state, "partial");
  assert.equal(m.addresses?.partial, true);
  assert.equal(m.addresses?.partialText, "Counted through block 1,200 of 5,000.");
  assert.equal(m.addresses?.throughHeight, 1_200);
});

test("the recent-days line states the span it really covers", () => {
  assert.equal(pulseModel({ height: 1, network: null, history: history() }).newRecently?.text, "37 new in the last 24 hours of blocks");
  assert.equal(pulseModel({ height: 1, network: null, history: history({ last_day: { blocks: 40, seconds: 7_300, new: 0 } }) }).newRecently?.text, "0 new in the last 2 h of blocks");
  assert.equal(pulseModel({ height: 1, network: null, history: history({ last_day: { blocks: 0, seconds: 0, new: 0 } }) }).newRecently, null);
  assert.equal(spanText(90), "1 min");
  assert.equal(spanText(20), "20 s");
  assert.equal(spanText(-1), "");
});

test("the series needs two points; the sparkline is scaled into its box", () => {
  assert.deepEqual(pulseModel({ height: 1, network: null, history: history() }).series, [100, 250, 412]);
  assert.equal(pulseModel({ height: 1, network: null, history: history({ points: [{ height: 1, timestamp: 1, total: 1 }] }) }).series, null);
  assert.equal(sparkPath([1], 100, 20), null);
  assert.equal(sparkPath(null, 100, 20), null);
  const s = sparkPath([0, 5, 10], 100, 20, 0);
  assert.equal(s?.line, "M0 20 L50 10 L100 0");
  assert.equal(s?.area, "M0 20 L50 10 L100 0 L100 20 L0 20 Z");
  assert.equal(sparkPath([7, 7, 7], 100, 20, 0)?.line, "M0 10 L50 10 L100 10");
});
