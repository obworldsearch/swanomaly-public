// The AI history reader: a good answer is parsed, a wrong shape is refused whole, a missing endpoint is null.
import assert from "node:assert/strict";
import { test } from "node:test";

import { fetchAiHistory, parseAiHistory } from "../src/ai-history.ts";

const win = (n: number) => ({ window: n, first_version: 10 * n, model_version: 10 * n + 9, scored_runs: 40, brier: "0.080000", baseline_brier: "0.100000", skill: "0.200000" });
const good = { recorded_from_height: 12, persisted: true, window_blocks: 720, models: [{ table_id: 1003, code: "ATM-03", windows: [win(3), win(2)] }] };

test("a good answer is read and its windows are put in order", () => {
  const h = parseAiHistory(good);
  assert.ok(h);
  assert.equal(h.recorded_from_height, 12);
  assert.deepEqual(h.models[0]?.windows.map((w) => w.window), [2, 3]);
});

test("a wrong shape is refused whole", () => {
  assert.equal(parseAiHistory(null), null);
  assert.equal(parseAiHistory({ ...good, window_blocks: 0 }), null);
  assert.equal(parseAiHistory({ ...good, models: [{ table_id: "x", windows: [] }] }), null);
  assert.equal(parseAiHistory({ ...good, models: [{ table_id: 1, windows: [{ window: 1 }] }] }), null);
});

test("the fetch helper asks the right path and turns a 404 or a failure into null", async () => {
  const seen: string[] = [];
  const ok = (async (u: string | URL | Request) => (seen.push(String(u)), new Response(JSON.stringify(good)))) as typeof fetch;
  assert.ok(await fetchAiHistory("https://api.example/", ok));
  assert.deepEqual(seen, ["https://api.example/v1/ai/history"]);
  assert.equal(await fetchAiHistory("https://api.example", (async () => new Response("{}", { status: 404 })) as typeof fetch), null);
  assert.equal(
    await fetchAiHistory("https://api.example", (async () => {
      throw new Error("down");
    }) as typeof fetch),
    null,
  );
});
