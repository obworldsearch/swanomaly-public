// @swanomaly/sdk against a fake fetch: paths, query strings, errors, broadcast and stream messages.
import assert from "node:assert/strict";
import { test } from "node:test";

import { ApiError, createClient, oneIn, parseStreamMessage } from "../src/index.ts";

type Call = { url: string; init: RequestInit | undefined };

function fake(status: number, body: unknown, calls: Call[]): typeof fetch {
  return (async (input: string | URL | Request, init?: RequestInit) => {
    calls.push({ url: String(input), init });
    return new Response(typeof body === "string" ? body : JSON.stringify(body), { status });
  }) as typeof fetch;
}

test("requests the documented paths with their query strings", async () => {
  const calls: Call[] = [];
  const c = createClient({ baseUrl: "https://api.swanomaly.example/", fetch: fake(200, [], calls) });
  await c.blocks({ before: 10, limit: 5 });
  await c.blocks();
  await c.block(42);
  await c.block("ab".repeat(32));
  await c.addressTransactions("dswnm1xyz", 3);
  await c.tables();
  assert.deepEqual(
    calls.map((x) => x.url),
    [
      "https://api.swanomaly.example/v1/blocks?before=10&limit=5",
      "https://api.swanomaly.example/v1/blocks",
      "https://api.swanomaly.example/v1/blocks/42",
      `https://api.swanomaly.example/v1/blocks/${"ab".repeat(32)}`,
      "https://api.swanomaly.example/v1/address/dswnm1xyz/txs?limit=3",
      "https://api.swanomaly.example/v1/tables",
    ],
  );
  assert.equal(c.streamUrl(7), "wss://api.swanomaly.example/v1/stream?from=7");
});

test("API errors carry the status and the server's message", async () => {
  const c = createClient({ baseUrl: "http://x", fetch: fake(404, { error: "not found" }, []) });
  await assert.rejects(c.status(), (e: unknown) => e instanceof ApiError && e.status === 404 && e.message === "not found");
  const d = createClient({ baseUrl: "http://x", fetch: fake(429, "rate limited", []) });
  await assert.rejects(d.status(), (e: unknown) => e instanceof ApiError && e.status === 429);
});

test("broadcast posts the raw hex and returns the id", async () => {
  const calls: Call[] = [];
  const c = createClient({ baseUrl: "http://x", fetch: fake(200, { id: "beef" }, calls) });
  assert.equal(await c.broadcast("00aa"), "beef");
  assert.equal(calls[0]?.init?.method, "POST");
  assert.equal(calls[0]?.init?.body, JSON.stringify({ raw: "00aa" }));
});

test("stream messages are blocks or rollbacks; rarity reads as 1 in 2^bits", () => {
  assert.deepEqual(parseStreamMessage('{"reorg":12}'), { kind: "reorg", height: 12 });
  const m = parseStreamMessage('{"height":13,"hash":"aa","rarity_bits":"8.00"}');
  assert.equal(m.kind, "block");
  assert.equal(m.kind === "block" && m.block.height, 13);
  assert.equal(oneIn("8.00"), "1 in 2^8.00 attempts");
});

test("account lookups take any address of the network as is, classical (version 0x00) or hybrid (version 0x01)", async () => {
  const calls: Call[] = [];
  const c = createClient({ baseUrl: "https://api.swanomaly.example", fetch: fake(200, {}, calls) });
  const classical = "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn";
  const hybrid = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh";
  await c.account(classical);
  await c.account(hybrid);
  await c.rewards(hybrid, { limit: 2 });
  assert.deepEqual(
    calls.map((x) => x.url),
    [
      `https://api.swanomaly.example/v1/address/${classical}`,
      `https://api.swanomaly.example/v1/address/${hybrid}`,
      `https://api.swanomaly.example/v1/address/${hybrid}/rewards?limit=2`,
    ],
  );
});

test("model weights and sponsorship campaigns have their own calls", async () => {
  const calls: Call[] = [];
  const c = createClient({ baseUrl: "http://x", fetch: fake(200, [], calls) });
  await c.aiWeights(1003);
  await c.aiWeights(1003, 17);
  await c.sponsorships();
  await c.sponsorships(1004);
  assert.deepEqual(
    calls.map((x) => x.url),
    ["http://x/v1/ai/1003/weights", "http://x/v1/ai/1003/weights?height=17", "http://x/v1/sponsorships", "http://x/v1/sponsorships?table_id=1004"],
  );
});
