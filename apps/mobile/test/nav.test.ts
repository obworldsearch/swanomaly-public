import assert from "node:assert/strict";
import { test } from "node:test";

import { START, TABS, move } from "../src/nav.ts";

test("five tabs, Home first", () => {
  assert.deepEqual([...TABS], ["Home", "Activity", "Rigs", "Explore", "Settings"]);
  assert.equal(START.tab, "Home");
  assert.equal(START.flow, null);
});

test("a flow opens over its tab and Back returns to it", () => {
  const fromActivity = move(move(START, { type: "tab", tab: "Activity" }), { type: "open", flow: { kind: "tx", id: "abc" } });
  assert.deepEqual(fromActivity.flow, { kind: "tx", id: "abc" });
  assert.equal(fromActivity.tab, "Activity");
  assert.deepEqual(move(fromActivity, { type: "back" }), { tab: "Activity", flow: null, from: null });
  const send = move(START, { type: "open", flow: { kind: "send" } });
  assert.equal(send.flow?.kind, "send");
  assert.equal(move(send, { type: "back" }).tab, "Home");
});

test("pressing a tab closes any flow", () => {
  const sending = move(START, { type: "open", flow: { kind: "send" } });
  assert.deepEqual(move(sending, { type: "tab", tab: "Settings" }), { tab: "Settings", flow: null, from: null });
  assert.deepEqual(move(START, { type: "back" }), START);
});
