// Device health, the table's family colour, earnings (unknown is not zero) and the block-found celebration.
import assert from "node:assert/strict";
import { test } from "node:test";

import type { EarningsData } from "../src/commands.ts";
import { CARD_EVERY_MS, DEFAULT_PREFS, detectBlock, effects, fullCard, parsePrefs, scenePace } from "../src/celebration.ts";
import type { EngineView } from "../src/engine-view.ts";
import { GPU_MISSING, HEAT_MARGIN_C, cpuHealth, gpuHealth, threadsText } from "../src/devices-view.ts";
import { paidSince, startOfDay, summarise } from "../src/earnings-view.ts";
import { GROUPS, familyColor, familyOfTable, tableInfo } from "../src/table-view.ts";

test("the processor card: mining, near the limit, paused for heat, idle, and a sensor that is not reported", () => {
  const base = { mining: true, pausedForHeat: false, temperatureC: 60, limitC: 85 };
  assert.equal(cpuHealth(base).state, "mining");
  assert.equal(cpuHealth({ ...base, temperatureC: 85 - HEAT_MARGIN_C }).state, "near-limit");
  assert.equal(cpuHealth({ ...base, temperatureC: 79 }).state, "mining");
  const hot = cpuHealth({ ...base, pausedForHeat: true });
  assert.equal(hot.state, "paused-heat");
  assert.equal(hot.tone, "warning");
  assert.match(hot.detail, /resumes at 80 °C/);
  assert.equal(cpuHealth({ ...base, mining: false }).state, "idle");
  const blind = cpuHealth({ ...base, temperatureC: null });
  assert.equal(blind.state, "mining");
  assert.match(blind.detail, /does not report/);
});

test("the graphics card: turned off, the processor mining instead (not a fault), near the limit, mining, and not found at all", () => {
  const g = { temperature_c: 50 };
  const i = { enabled: true, mining: true, limitC: 85 };
  const engine = (kind: EngineView["kind"]): EngineView => ({ kind, tone: "info", label: "", headline: "", detail: "", todo: null });
  assert.equal(gpuHealth(g, { ...i, enabled: false }).state, "turned-off");
  const noEngine = gpuHealth(g, { ...i, engine: engine("cpu-no-gpu-engine") });
  assert.equal(noEngine.state, "no-engine");
  assert.equal(noEngine.tone, "info", "no GPU engine for this computer is information, not a warning");
  assert.match(noEngine.detail, /processor mines it/);
  assert.equal(gpuHealth(g, { ...i, engine: engine("cpu-faster") }).label, "Processor is faster");
  assert.equal(gpuHealth(g, { ...i, engine: engine("cpu-gpu-unusable") }).tone, "info");
  assert.equal(gpuHealth(g, { ...i, engine: engine("none-card-only") }).tone, "warning", "the one case that costs blocks is the one that warns");
  assert.equal(gpuHealth({ temperature_c: 82 }, i).state, "near-limit");
  assert.equal(gpuHealth(g, { ...i, engine: engine("gpu") }).state, "mining");
  assert.equal(gpuHealth(g, { ...i, mining: false }).state, "idle");
  assert.equal(GPU_MISSING.state, "missing");
  assert.equal(GPU_MISSING.tone, "neutral", "a missing card is not an error");
  assert.equal(threadsText({ threads: 8, cores: 16 }), "8 of 16 threads");
});

test("the 29 table ids map to a family, and the eight groups to a colour token", () => {
  assert.equal(familyOfTable(1011)?.code, "ATM");
  assert.equal(familyOfTable(3011)?.code, "HYD");
  assert.equal(familyOfTable(29_001)?.code, "ALF");
  assert.equal(familyOfTable(0), null);
  assert.equal(familyOfTable(99_000), null);
  const info = tableInfo([3011, 2])!;
  assert.equal(info.name, "Hydrology and water");
  assert.equal(info.code, "HYD · table 3011");
  assert.equal(info.version, 2);
  assert.equal(tableInfo([99_000, 1])!.name, "Table 99000");
  // A launch table is called by its own name and code, in its family colour.
  const rain = tableInfo([1003, 1])!;
  assert.equal(rain.name, "Extreme rainfall");
  assert.equal(rain.code, "ATM-03 · table 1003");
  assert.equal(rain.family?.group, "earth");
  assert.equal(tableInfo([9004, 1])!.name, "Ionospheric blackout");
  assert.equal(tableInfo(null), null);
  assert.equal(GROUPS.length, 8);
  assert.equal(familyColor("infrastructure"), "var(--theme-family-infra)");
  assert.equal(familyColor("water"), "var(--theme-family-water)");
});

const DATA: EarningsData = {
  address: "dswnm1x",
  rewards: {
    blocks: [{ height: 10, hash: "aa", timestamp: 1_800_000_100, table_id: 1011, reward: 270_000_000, fees: 0 }],
    shares: [{ height: 9, timestamp: 1_799_000_000, shares: 2, paid: 4, per_share: 1_000, amount: 2_000 }],
  },
  txs: [],
  tables: [],
};

test("earnings that could not be read are unknown, those that were read and are empty are a real zero", () => {
  const now = 1_800_000_500;
  const unknown = summarise(null, now);
  assert.deepEqual(unknown, { today: null, week: null, total: null, blocks: null });
  const empty = summarise({ ...DATA, rewards: { blocks: [], shares: [] } }, now);
  assert.equal(empty.today, 0n);
  assert.equal(empty.blocks, 0);
  const some = summarise(DATA, now);
  assert.equal(some.today, 270_000_000n, "only today's block, in cygnets");
  assert.equal(some.total, 270_002_000n);
  assert.equal(some.blocks, 1);
  assert.equal(paidSince(null, 0), null);
  assert.equal(startOfDay(1_800_000_500) % 86_400, 0);
});

const MINER = { blocks: 2, last_block_height: 77, last_block_hash: "cd".repeat(32), last_block_table: 3011, last_block_unix: 1_800_000_000 };

test("a new block is celebrated once; the first reading only sets the baseline", () => {
  assert.equal(detectBlock(null, MINER), null);
  assert.equal(detectBlock(2, MINER), null);
  const e = detectBlock(1, MINER)!;
  assert.deepEqual([e.height, e.tableId, e.count], [77, 3011, 2]);
  assert.equal(detectBlock(1, { ...MINER, last_block_hash: null }), null, "details not known yet");
  assert.equal(detectBlock(3, MINER), null, "a count that went down");
});

test("preferences default to a quiet celebration, survive garbage, and reduced motion removes the sweep", () => {
  assert.deepEqual(parsePrefs(null), DEFAULT_PREFS);
  assert.deepEqual(parsePrefs("not json"), DEFAULT_PREFS);
  assert.deepEqual(parsePrefs('{"celebrate":false,"chime":"yes"}'), { celebrate: false, chime: false, scenes: true });
  assert.equal(DEFAULT_PREFS.chime, false, "no sound by default");
  assert.deepEqual(effects(DEFAULT_PREFS, false), { sweep: true, chime: false });
  assert.deepEqual(effects(DEFAULT_PREFS, true), { sweep: false, chime: false });
  assert.deepEqual(effects({ celebrate: true, chime: true }, true), { sweep: false, chime: true });
  assert.deepEqual(effects({ celebrate: false, chime: true }, false), { sweep: false, chime: false });
});

test("a node's address prefix is shown as the network name, an unknown one as it came", async () => {
  const { networkName } = await import("../src/status.ts");
  assert.equal(networkName("swnm"), "mainnet");
  assert.equal(networkName("tswnm"), "testnet");
  assert.equal(networkName("xyz"), "xyz");
});

test("blocks that come quickly get one full card, then one line each until the delay has passed", () => {
  assert.equal(fullCard(false, null, 5_000), true, "the first block of the session");
  assert.equal(fullCard(false, 5_000, 9_000), false, "the next one, seconds after the card was closed");
  assert.equal(fullCard(false, 5_000, 5_000 + CARD_EVERY_MS - 1), false);
  assert.equal(fullCard(false, 5_000, 5_000 + CARD_EVERY_MS), true, "rare blocks keep their card");
  assert.equal(fullCard(true, 5_000, 9_000), true, "a card still open is refreshed, not swapped under the pointer");
});

test("the four mining modes go to the two switches and back", async () => {
  const { miningMode, withMode, withCard, cardOn, deviceRate, nvidiaIndexes } = await import("../src/devices-view.ts");
  const base = { cpu_enabled: true, cpu_temp_limit_c: 90, gpu_enabled: false, gpu_power_limit_w: null, gpu_temp_limit_c: 83 };
  for (const mode of ["auto", "cpu", "gpu", "cpu+gpu"] as const) assert.equal(miningMode(withMode(base, mode)), mode);
  const one = withCard(base, 1, true, 3);
  assert.deepEqual([cardOn(one, 0), cardOn(one, 1), cardOn(one, 2)], [false, true, false]);
  const none = withCard(withMode(base, "gpu"), 0, false, 1);
  assert.equal(miningMode(none), "cpu");
  assert.equal(deviceRate([{ device: "gpu0", attempts_per_second: 5 }], "gpu0"), 5);
  assert.equal(deviceRate([], "cpu"), null);
  assert.deepEqual(nvidiaIndexes([{ vendor: "NVIDIA" }, { vendor: "AMD" }, { vendor: "NVIDIA" }]), [0, null, 1]);
});

test("the 3D scenes leave the graphics card to the miner", () => {
  assert.ok(scenePace({ scenes: true }, true, true) < scenePace({ scenes: true }, false, true), "fewer pictures while mining");
  assert.equal(scenePace({ scenes: true }, true, false), 0, "none when another window is in use");
  assert.equal(scenePace({ scenes: false }, false, true), 0, "none when turned off");
});
