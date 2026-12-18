// Logic of the component library: hash truncation, amount formatting, table sorting, pagination,
// copy state and sparkline geometry.
import assert from "node:assert/strict";
import { test } from "node:test";

import { formatAmount, amountParts, group } from "../src/components/amount.ts";
import { copyMessage, copyReducer, copyText } from "../src/components/copy.ts";
import { hashParts, truncateMiddle } from "../src/components/hash.ts";
import { pageRange, pageSummary } from "../src/components/pagination.ts";
import { sparkline } from "../src/components/sparkline.ts";
import { ariaSort, compareValues, nextSort, sortRows, type SortState, type SortValue } from "../src/components/table.ts";

test("hash: first 8, ellipsis, last 6", () => {
  const h = "0x" + "a1b2c3d4e5f60718".repeat(4);
  assert.equal(truncateMiddle(h), "0xa1b2c3\u2026160718".replace("160718", h.slice(-6)));
  assert.equal(truncateMiddle(h).length, 8 + 1 + 6);
  assert.deepEqual(hashParts(h), { head: h.slice(0, 8), tail: h.slice(-6), truncated: true });
});

test("hash: short values and the break-even length stay whole", () => {
  assert.equal(truncateMiddle("abc"), "abc");
  assert.equal(truncateMiddle(""), "");
  assert.equal(truncateMiddle("a".repeat(15)), "a".repeat(15)); // 8 + 6 + 1: nothing gained
  assert.equal(truncateMiddle("a".repeat(16)), "aaaaaaaa\u2026aaaaaa");
  assert.equal(truncateMiddle("abcdefghij", 3, 0), "abc\u2026"); // no tail: slice(-0) must not return everything
  assert.throws(() => truncateMiddle("abc", -1, 2), RangeError);
  assert.throws(() => hashParts("abc", 1.5, 2), RangeError);
});

test("amount: fixed 8 decimals, grouped, exact", () => {
  assert.equal(formatAmount(0n), "0.00000000 SWNM");
  assert.equal(formatAmount(1n), "0.00000001 SWNM");
  assert.equal(formatAmount(123_456_789_012n), "1,234.56789012 SWNM");
  assert.equal(formatAmount(2_000_000_000_000_000n), "20,000,000.00000000 SWNM");
  assert.equal(formatAmount(500_000_000), "5.00000000 SWNM");
  assert.equal(formatAmount("123456789", { unit: false }), "1.23456789");
  assert.equal(formatAmount(9_007_199_254_740_993n, { unit: false }), "90,071,992.54740993"); // beyond 2^53: still exact
});

test("amount: fewer decimals round toward zero by default, or to nearest", () => {
  assert.equal(formatAmount(199_999_999n, { decimals: 2 }), "1.99 SWNM");
  assert.equal(formatAmount(199_999_999n, { decimals: 2, rounding: "nearest" }), "2.00 SWNM");
  assert.equal(formatAmount(150_000_000n, { decimals: 0 }), "1 SWNM");
  assert.equal(formatAmount(150_000_000n, { decimals: 0, rounding: "nearest" }), "2 SWNM");
  assert.equal(formatAmount(-150_000_000n, { decimals: 0, rounding: "nearest" }), "\u22122 SWNM");
  assert.deepEqual(amountParts(123_456_789n, 3), { negative: false, whole: "1", fraction: "234" });
});

test("amount: signs use the true minus, zero has none", () => {
  assert.equal(formatAmount(-250_000_000n), "\u22122.50000000 SWNM");
  assert.equal(formatAmount(250_000_000n, { signDisplay: "always" }), "+2.50000000 SWNM");
  assert.equal(formatAmount(0n, { signDisplay: "always" }), "0.00000000 SWNM");
  assert.equal(formatAmount(-1n, { decimals: 2 }), "0.00 SWNM"); // rounds to zero: no "-0.00"
  assert.equal(formatAmount(-1n, { decimals: 2, signDisplay: "always" }), "0.00 SWNM");
});

test("amount: invalid input is refused, not shown as a number", () => {
  assert.throws(() => formatAmount(1.5), RangeError);
  assert.throws(() => formatAmount("12.5"), RangeError);
  assert.throws(() => formatAmount(1n, { decimals: 9 }), RangeError);
  assert.throws(() => formatAmount(1n, { decimals: -1 }), RangeError);
  assert.equal(group("1234567"), "1,234,567");
  assert.equal(group("123"), "123");
});

const rows = [
  { id: "a", name: "block 10", height: 10n, fee: 2.5 as number | null },
  { id: "b", name: "block 9", height: 9n, fee: null },
  { id: "c", name: "Block 100", height: 100n, fee: 0.5 },
  { id: "d", name: "block 2", height: 2n, fee: 2.5 },
];
const get = (r: (typeof rows)[number], col: string) => (r as unknown as Record<string, SortValue>)[col];
const ids = (xs: typeof rows) => xs.map((r) => r.id).join("");

test("table: sort cycle and aria-sort", () => {
  let s: SortState = null;
  s = nextSort(s, "height");
  assert.deepEqual(s, { columnId: "height", direction: "asc" });
  assert.equal(ariaSort(s, "height"), "ascending");
  assert.equal(ariaSort(s, "fee"), "none");
  s = nextSort(s, "height");
  assert.equal(ariaSort(s, "height"), "descending");
  assert.equal(nextSort(s, "height"), null);
  assert.deepEqual(nextSort(s, "fee"), { columnId: "fee", direction: "asc" });
});

test("table: numeric, bigint and natural-text ordering", () => {
  assert.equal(ids(sortRows(rows, { columnId: "height", direction: "asc" }, get)), "dbac");
  assert.equal(ids(sortRows(rows, { columnId: "height", direction: "desc" }, get)), "cabd");
  assert.equal(ids(sortRows(rows, { columnId: "name", direction: "asc" }, get)), "dbac"); // "block 2" < "block 9" < "block 10" < "Block 100"
  assert.equal(compareValues(10n, 9), 1);
  assert.equal(compareValues(new Date(5), new Date(7)), -1);
  assert.equal(compareValues(false, true), -1);
});

test("table: unknown values go last in both directions, ties keep their order, input untouched", () => {
  const before = ids(rows);
  assert.equal(ids(sortRows(rows, { columnId: "fee", direction: "asc" }, get)), "cadb");
  assert.equal(ids(sortRows(rows, { columnId: "fee", direction: "desc" }, get)), "adcb");
  assert.equal(ids(sortRows(rows, null, get)), before);
  assert.equal(ids(rows), before);
});

test("pagination: constant slots, gaps only where pages are hidden", () => {
  assert.deepEqual(pageRange(1, 1), [1]);
  assert.deepEqual(pageRange(3, 7), [1, 2, 3, 4, 5, 6, 7]);
  assert.deepEqual(pageRange(1, 20), [1, 2, 3, 4, 5, "gap", 20]);
  assert.deepEqual(pageRange(4, 20), [1, 2, 3, 4, 5, "gap", 20]);
  assert.deepEqual(pageRange(10, 20), [1, "gap", 9, 10, 11, "gap", 20]);
  assert.deepEqual(pageRange(17, 20), [1, "gap", 16, 17, 18, 19, 20]);
  assert.deepEqual(pageRange(20, 20), [1, "gap", 16, 17, 18, 19, 20]);
  assert.deepEqual(pageRange(0, 0), []);
  for (let p = 1; p <= 20; p++) assert.equal(pageRange(p, 20).length, 7);
  assert.deepEqual(pageSummary(2, 20, 45), { from: 21, to: 40, total: 45 });
  assert.deepEqual(pageSummary(3, 20, 45), { from: 41, to: 45, total: 45 });
  assert.deepEqual(pageSummary(1, 20, 0), { from: 0, to: 0, total: 0 });
});

test("copy: state machine and screen-reader messages", () => {
  assert.equal(copyReducer("idle", "success"), "copied");
  assert.equal(copyReducer("idle", "error"), "failed");
  assert.equal(copyReducer("copied", "reset"), "idle");
  assert.equal(copyReducer("failed", "reset"), "idle");
  assert.equal(copyReducer("idle", "reset"), "idle");
  assert.equal(copyReducer("copied", "success"), "copied");
  assert.equal(copyMessage("idle", "Hash"), "");
  assert.equal(copyMessage("copied", "Hash"), "Hash copied to clipboard");
  assert.match(copyMessage("failed", "Address"), /^Could not copy the address\./);
});

test("copy: writes the exact text and reports failure without throwing", async () => {
  const written: string[] = [];
  assert.equal(await copyText("0xabc", { writeText: async (t) => void written.push(t) }), "copied");
  assert.deepEqual(written, ["0xabc"]);
  assert.equal(await copyText("x", { writeText: async () => { throw new Error("denied"); } }), "failed");
  assert.equal(await copyText("x", null), "failed");
  assert.equal(await copyText("x"), "failed");
});

test("sparkline: geometry stays inside the box and skips bad values", () => {
  const g = sparkline([1, 3, 2, 5], 100, 20, 2);
  assert.equal(g.path, "M2 18 L34 10 L66 14 L98 2");
  assert.deepEqual(g.last, { x: 98, y: 2 });
  assert.deepEqual([g.min, g.max], [1, 5]);
  assert.equal(sparkline([4, 4, 4], 100, 20).path, "M2 10 L50 10 L98 10");
  assert.equal(sparkline([1], 100, 20).path, "");
  assert.equal(sparkline([1, NaN, Infinity, 2], 100, 20).path, "M2 18 L98 2");
  assert.equal(sparkline([], 100, 20).last, null);
});
