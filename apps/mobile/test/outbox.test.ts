import assert from "node:assert/strict";
import { test } from "node:test";

import { stillPending } from "@swanomaly/wallet";

import { outbox, pendingNonce } from "../src/outbox.ts";

const entry = (id: string) => ({ id, from: "a", to: "b", amount: 1, fee: 2, at: 3 });

test("the outbox keeps the newest first, tells its listeners and forgets on reset", () => {
  outbox.reset();
  let calls = 0;
  const off = outbox.subscribe(() => calls++);
  outbox.add(entry("1"));
  outbox.add(entry("2"));
  outbox.add(entry("1"));
  assert.deepEqual(outbox.all().map((e) => e.id), ["1", "2"]);
  assert.equal(calls, 3);
  pendingNonce.set("a", 5);
  off();
  outbox.reset();
  assert.equal(outbox.all().length, 0);
  assert.equal(pendingNonce.size, 0);
  assert.equal(calls, 3);
});

test("a payment stays pending until the chain lists it", () => {
  outbox.reset();
  outbox.add(entry("x"));
  outbox.add(entry("y"));
  assert.deepEqual(stillPending(outbox.all(), []).map((e) => e.id), ["y", "x"]);
  assert.deepEqual(stillPending(outbox.all(), [{ id: "x" }]).map((e) => e.id), ["y"]);
  outbox.reset();
});
