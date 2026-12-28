import assert from "node:assert/strict";
import { test } from "node:test";

import { readAddresses, withBalance, type Listed } from "../lib/address-list.ts";

const total = 1_051;
const all: Listed["addresses"] = Array.from({ length: total }, (_, i) => ({ address: `swnm1${i}`, balance: i === 7 ? null : i, spendable: i === 7 ? null : i, first_height: i, roles: ["miner"] }));

const api = (asked: string[], most = 500) =>
  (async (input: RequestInfo | URL) => {
    const u = new URL(String(input));
    asked.push(u.pathname + u.search);
    const from = Number(u.searchParams.get("offset"));
    return Response.json({ height: 900, complete: true, total, offset: from, addresses: all.slice(from, from + Math.min(most, Number(u.searchParams.get("limit")))) });
  }) as typeof fetch;

test("every page of the address list is read, without a gap or a repeat", async () => {
  const asked: string[] = [];
  const got = await readAddresses("http://api", api(asked));
  assert.deepEqual(asked, [0, 500, 1000].map((o) => `/v1/addresses?limit=500&offset=${o}`));
  assert.equal(got?.total, total);
  assert.deepEqual(got?.addresses, all);
  // An API that gives smaller pages than asked is still read to the end.
  assert.deepEqual((await readAddresses("http://api", api([], 200)))?.addresses, all);
});

test("a missing balance is left out, never shown as zero", () => {
  const known = withBalance(all);
  assert.equal(known.length, total - 1);
  assert.ok(known.every((a) => a.address !== "swnm17"));
  assert.ok(known.some((a) => a.balance === 0));
});

test("an API without the list says so", async () => {
  assert.equal(await readAddresses("http://api", (async () => new Response("{}", { status: 404 })) as typeof fetch), null);
});
