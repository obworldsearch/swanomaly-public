// The engine of each table, read from the miner's own log lines, and the calm sentences about it.
import assert from "node:assert/strict";
import { test } from "node:test";

import { engineBadge, engineByTable, engineEvent, engineView } from "../src/engine-view.ts";

const line = (level: string, msg: string, table?: number) => `2026-12-18T09:00:01.123456Z  ${level} swanomaly_miner: ${msg}${table ? ` table=${table}` : ""}`;

test("each line the miner writes when it picks an engine is recognised, with its table", () => {
  assert.deepEqual(engineEvent(line("WARN", "the package has no CUDA engine for this host; mining on the CPU", 1003)), { table: 1003, kind: "cpu-no-gpu-engine" });
  assert.deepEqual(engineEvent(line("INFO", "mining on the GPU", 9004)), { table: 9004, kind: "gpu" });
  assert.deepEqual(engineEvent(line("INFO", "mining on the GPU (processor mining is turned off)", 9004)), { table: 9004, kind: "gpu" });
  assert.deepEqual(engineEvent(line("INFO", "the CPU engine is faster than the GPU engine for this table; mining on the CPU", 15001)), { table: 15001, kind: "cpu-faster" });
  assert.deepEqual(engineEvent(line("WARN", "the GPU engine is not usable; mining on the CPU", 1004)), { table: 1004, kind: "cpu-gpu-unusable" });
  assert.deepEqual(engineEvent(line("WARN", "the package has no CUDA engine for this host and processor mining is turned off: this table is not mined", 8006)), { table: 8006, kind: "none-card-only" });
  assert.deepEqual(engineEvent(line("WARN", "the GPU engine is not usable and processor mining is turned off: this table is not mined", 8006)), { table: 8006, kind: "none-card-only" });
  assert.deepEqual(engineEvent(line("WARN", "the package has no engine for this host", 23012)), { table: 23012, kind: "none" });
  assert.deepEqual(engineEvent(line("INFO", "engine loaded from package", 1003)), { table: 1003, kind: "cpu" });
  assert.equal(engineEvent(line("INFO", "engine loaded from package on the GPU", 1003)), null, "the card line is not a processor line");
  assert.equal(engineEvent("2026-12-18T09:00:01Z INFO miner started on mainnet with 4 threads"), null);
});

test("the plain engine line does not hide the reason the card was not used, and the last line of a table wins", () => {
  const lines = [
    line("WARN", "the package has no CUDA engine for this host; mining on the CPU", 1003),
    line("INFO", "engine loaded from package", 1003),
    line("INFO", "mining on the GPU", 9004),
    line("WARN", "the GPU engine is not usable; mining on the CPU", 9004),
  ];
  const m = engineByTable(lines);
  assert.equal(m.get(1003)?.kind, "cpu-no-gpu-engine");
  assert.equal(m.get(9004)?.kind, "cpu-gpu-unusable");
});

const base = { mining: true, event: null, gpuCount: 1, gpuVendor: "NVIDIA", gpuEnabled: true, cpuEnabled: true, tableName: "Extreme rainfall" };

test("no GPU engine for this computer is explained calmly, with what still works and what to do", () => {
  const v = engineView({ ...base, event: { table: 1003, kind: "cpu-no-gpu-engine" } });
  assert.equal(v.kind, "cpu-no-gpu-engine");
  assert.equal(v.tone, "info", "never a warning");
  assert.match(v.headline, /No GPU engine for Extreme rainfall/);
  assert.match(v.detail, /Nothing is wrong/);
  assert.match(v.detail, /shares and blocks count the same/);
  assert.match(v.todo ?? "", /nothing to install/i);
  assert.doesNotMatch(`${v.headline} ${v.detail} ${v.todo}`, /error|failed|fault|broken/i);
  const amd = engineView({ ...base, gpuVendor: "AMD", event: { table: 1003, kind: "cpu-no-gpu-engine" } });
  assert.match(amd.detail, /made by AMD; only NVIDIA cards can be used/);
});

test("the one case that costs blocks warns, and says how to fix it", () => {
  const v = engineView({ ...base, event: { table: 8006, kind: "none-card-only" } });
  assert.equal(v.tone, "warning");
  assert.match(v.todo ?? "", /Switch the processor back on/);
});

test("without a card, with the card off, before mining starts and before the first line, the callout still says something true", () => {
  assert.equal(engineView({ ...base, gpuCount: 0 }).kind, "no-card");
  assert.equal(engineView({ ...base, gpuEnabled: false }).kind, "card-off");
  assert.equal(engineView({ ...base, mining: false }).kind, "idle");
  const waiting = engineView({ ...base });
  assert.equal(waiting.kind, "unknown");
  assert.equal(waiting.tone, "neutral");
  assert.equal(engineView({ ...base, event: { table: 1003, kind: "gpu" } }).tone, "live");
  assert.equal(engineView({ ...base, event: { table: 1003, kind: "none" } }).tone, "info");
});

test("the per-table badge names the engine, and says nothing it does not know", () => {
  assert.equal(engineBadge("gpu").text, "Card");
  assert.equal(engineBadge("cpu-no-gpu-engine").text, "Processor");
  assert.equal(engineBadge("none-card-only").tone, "warning");
  assert.equal(engineBadge(undefined).text, "Not seen yet");
});
