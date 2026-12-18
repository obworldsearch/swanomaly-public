import assert from "node:assert/strict";
import { test } from "node:test";

import { frame, money, moneyParts, moneyShort } from "../src/money.ts";

test("amounts split into whole, two lead decimals and the rest, rounding toward zero", () => {
  assert.deepEqual(moneyParts(1_250_000_000), { negative: false, whole: "12", lead: "50", rest: "000000" });
  assert.deepEqual(moneyParts(123_456_789_012_345n), { negative: false, whole: "1,234,567", lead: "89", rest: "012345" });
  assert.deepEqual(moneyParts(0), { negative: false, whole: "0", lead: "00", rest: "000000" });
  assert.deepEqual(moneyParts(54_390), { negative: false, whole: "0", lead: "00", rest: "054390" });
});

test("money prints all eight decimals, a true minus sign and an optional plus", () => {
  assert.equal(money(1_250_000_000), "12.50000000 SWNM");
  assert.equal(money(-50_000_000), "\u22120.50000000 SWNM");
  assert.equal(money(1_100_000_000, { signed: true }), "+11.00000000 SWNM");
  assert.equal(money(0, { signed: true }), "0.00000000 SWNM");
  assert.equal(money(54_390, { unit: false }), "0.00054390");
});

test("a count-up frame never goes below zero and keeps the same formatting", () => {
  assert.deepEqual(frame(-5), moneyParts(0));
  assert.deepEqual(frame(1_250_000_000.4), moneyParts(1_250_000_000));
});

test("list amounts drop trailing zeros down to two decimals", () => {
  assert.equal(moneyShort(1_100_000_000, { signed: true }), "+11.00 SWNM");
  assert.equal(moneyShort(-50_000_000, { signed: true }), "\u22120.50 SWNM");
  assert.equal(moneyShort(54_390), "0.0005439 SWNM");
  assert.equal(moneyShort(123_456_789), "1.23456789 SWNM");
});
