// The mobile app starts on the same mainnet API as the desktop app and the miner, and the check before publishing accepts only a
// server that answers as the mainnet.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

import { PROBE, refusal } from "../scripts/check-mainnet.mts";
import { MAINNET_API } from "../src/launch.ts";

const server = (chainId: number, addressStatus = 200) =>
  (async (input: string) =>
    input.endsWith("/v1/network")
      ? Response.json({ node: { chain_id: chainId, network: chainId === 1 ? "swnm" : "tswnm" } })
      : new Response("{}", { status: addressStatus })) as unknown as typeof fetch;

test("the mobile mainnet API is the one of the other programs", () => {
  const rust = String(readFileSync(join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "crates", "swanomaly-miner", "src", "launch.rs"), "utf8"));
  assert.equal(MAINNET_API, /pub const LAUNCH_API: &str = "([^"]+)";/.exec(rust)?.[1]);
});

test("only a mainnet server passes the check", async () => {
  assert.match(PROBE, /^swnm1/);
  assert.equal(await refusal("https://api.example.org", server(1)), null);
  assert.match((await refusal("https://api.example.org", server(2)))!, /chain 2 \(tswnm\), not the mainnet/);
  assert.match((await refusal("https://api.example.org", server(1, 400)))!, /does not read a mainnet address/);
  assert.match((await refusal("http://api.example.org", server(1)))!, /https/);
  assert.match((await refusal("https://api.example.org/v1", server(1)))!, /nothing after the host/);
});
