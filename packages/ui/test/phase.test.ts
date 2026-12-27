import assert from "node:assert/strict";
import { test } from "node:test";

import { LINK_CLOSE_AT, MAINNET_BANNER, mainnetWatch, operational } from "../src/phase.ts";

const after = LINK_CLOSE_AT + 86_400_000;
const network = (name: string | null) => ({ height: 5, node: name === null ? null : { network: name } });
const tip = (height: number, at: number) => [{ height, timestamp: at / 1000 }];

test("linking closes at the end of the minute 23:59 UTC of 25 December", () => {
  assert.equal(new Date(LINK_CLOSE_AT).toISOString(), "2026-12-26T00:00:00.000Z");
  assert.equal(MAINNET_BANNER.linking[1], "Testnet address linking remains open until December 25, 23:59 UTC.");
});

test("only a recent mainnet block counts as the mainnet at work", () => {
  assert.equal(operational(network("mainnet"), tip(1, after), after), true);
  assert.equal(operational(network("testnet"), tip(6138, after), after), false);
  assert.equal(operational(network("devnet"), tip(9, after), after), false);
  assert.equal(operational(network(null), tip(9, after), after), false);
  assert.equal(operational(network("mainnet"), tip(0, after), after), false);
  assert.equal(operational(network("mainnet"), tip(40, after), after + 7 * 3_600_000), false);
  assert.equal(operational(network("mainnet"), tip(40, LINK_CLOSE_AT - 1000), after), false);
  assert.equal(operational(network("mainnet"), [], after), false);
  assert.equal(operational(null, null, after), false);
});

/** An API that answers what `answers()` gives, and counts the reads. */
function api(answers: () => { network: unknown; blocks: unknown } | null) {
  const seen = { reads: 0 };
  const doFetch = (async (input: RequestInfo | URL) => {
    seen.reads++;
    const a = answers();
    if (a === null) throw new Error("down");
    return Response.json(String(input).includes("/v1/network") ? a.network : a.blocks);
  }) as typeof fetch;
  return { seen, doFetch };
}

test("the state changes by itself at the closing time, with the API silent", async () => {
  let now = LINK_CLOSE_AT - 2000;
  const { doFetch } = api(() => null);
  const state = mainnetWatch("http://api", { doFetch, clock: () => now });
  assert.deepEqual(await state(), { live: false, linking: true, closesInMs: 2000 });
  now = LINK_CLOSE_AT;
  assert.deepEqual(await state(), { live: false, linking: false, closesInMs: null });
});

test("once seen at work, the mainnet stays seen, and the API is not asked again", async () => {
  let now = after;
  let up = false;
  const { seen, doFetch } = api(() => (up ? { network: network("mainnet"), blocks: tip(3, now) } : null));
  const state = mainnetWatch("http://api/", { doFetch, clock: () => now });
  assert.equal((await state()).live, false);
  up = true;
  assert.equal((await state()).live, false, "a recent answer is reused");
  now += 16_000;
  assert.equal((await state()).live, true);
  const reads = seen.reads;
  up = false;
  now += 3_600_000;
  assert.equal((await state()).live, true);
  assert.equal(seen.reads, reads);
});

test("it can be switched off by hand, and by nothing else", async () => {
  const { doFetch } = api(() => null);
  assert.equal((await mainnetWatch("http://api", { override: "live", doFetch })()).live, true);
  assert.equal((await mainnetWatch("http://api", { override: "launching", doFetch, clock: () => after })()).live, false);
});
