import assert from "node:assert/strict";
import { test } from "node:test";

import { decodeNotice, encodeNotice } from "../lib/notice.ts";

// Review 2026-12-19, E-3: a notice is what the action wrote, never text from an address.
test("a notice survives the cookie and anything else is no notice", () => {
  assert.deepEqual(decodeNotice(encodeNotice("done", "Study requested.")), { kind: "done", text: "Study requested." });
  assert.deepEqual(decodeNotice(encodeNotice("error", "a ; b \"c\" é")), { kind: "error", text: "a ; b \"c\" é" });
  assert.equal(decodeNotice(undefined), null);
  assert.equal(decodeNotice(""), null);
  assert.equal(decodeNotice("not json"), null);
  assert.equal(decodeNotice(encodeURIComponent(JSON.stringify({ kind: "warning", text: "x" }))), null);
  assert.equal(decodeNotice(encodeURIComponent(JSON.stringify({ kind: "done", text: 5 }))), null);
  assert.equal(decodeNotice(encodeURIComponent(JSON.stringify({ kind: "done", text: "" }))), null);
  assert.equal(decodeNotice(encodeURIComponent(JSON.stringify(["done", "x"]))), null);
  assert.equal(decodeNotice(encodeURIComponent("null")), null);
});

test("a long text is cut when written and refused when read", () => {
  const cut = decodeNotice(encodeNotice("done", "x".repeat(5000)));
  assert.equal(cut?.text.length, 400);
  assert.equal(decodeNotice(encodeURIComponent(JSON.stringify({ kind: "done", text: "x".repeat(401) }))), null);
});
