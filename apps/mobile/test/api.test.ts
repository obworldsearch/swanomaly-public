import assert from "node:assert/strict";
import { test } from "node:test";

import { api } from "../src/api.ts";

test("API paths and errors", async () => {
  const seen: string[] = [];
  globalThis.fetch = (async (url: string, init?: RequestInit) => {
    seen.push(`${init?.method ?? "GET"} ${url}`);
    if (url.endsWith("/v1/tx")) return new Response(JSON.stringify({ error: "fee too low" }), { status: 422 });
    return new Response(JSON.stringify([]), { status: 200 });
  }) as typeof fetch;
  const a = api("http://api.example/");
  await a.blocks(3);
  await a.history("dswnm1x");
  await assert.rejects(a.broadcast("00"), /fee too low/);
  assert.deepEqual(seen, ["GET http://api.example/v1/blocks?limit=3", "GET http://api.example/v1/address/dswnm1x/txs?limit=30", "POST http://api.example/v1/tx"]);
});
