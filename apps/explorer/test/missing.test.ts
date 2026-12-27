import assert from "node:assert/strict";
import { test } from "node:test";

import { isMalformedRecord } from "../lib/missing.ts";

const hash = "ab".repeat(32);

test("malformed record identifiers are missing pages", () => {
  for (const p of ["/block/zz", "/tx/12", "/address/zz", "/tables/nothing", "/discoveries/0", "/discoveries/x"]) {
    assert.equal(isMalformedRecord(p), true, p);
  }
});

test("well-formed identifiers, lists and other paths are left to the page", () => {
  const ok = ["/", "/blocks", "/block/12", `/block/${hash}`, `/tx/${hash}`, "/address/swnm1qqqqqqqqqqqqqqqqqqqqqqq", "/tables/3", "/tables/ATM-03", "/tables/atm03", "/discoveries/7", "/block/12/", "/constructor/x", "/toString/x"];
  for (const p of ok) assert.equal(isMalformedRecord(p), false, p);
});
