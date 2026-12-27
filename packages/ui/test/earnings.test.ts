// Earnings rebuilt from chain data, daily totals and the CSV export (§17.3).
import assert from "node:assert/strict";
import { test } from "node:test";

import { dailyTotals, earningLabel, earningRows, earningsCsv, totalOf } from "../src/earnings.ts";
import { memoText } from "../src/format.ts";

const me = "dswnm1me";
const day = 1_800_000_000; // 2027-01-15 08:00:00 UTC
const rewards = {
  blocks: [{ height: 12, hash: "ab".repeat(32), timestamp: day + 86_400 * 2, reward: 279_000_010 }],
  shares: [
    { height: 10, timestamp: day, shares: 2, amount: 325_500_000 },
    { height: 11, timestamp: day + 60, shares: 1, amount: 162_750_000 },
  ],
};

test("rows: blocks and shares of this address, newest first", () => {
  const rows = earningRows(rewards);
  assert.deepEqual(
    rows.map((r) => [r.height, r.kind, r.amount]),
    [
      [12, "block", 279_000_010n],
      [11, "share", 162_750_000n],
      [10, "share", 325_500_000n],
    ],
  );
  assert.equal(totalOf(rows), 767_250_010n, "the protocol pays nothing but blocks and shares (ADR 0140, ADR 0143)");
  assert.equal(earningLabel(rows[1]!), "Share payout");
});

test("daily totals fill the days between", () => {
  const days = dailyTotals(earningRows(rewards));
  assert.deepEqual(days.map((d) => d.day), ["2027-01-15", "2027-01-16", "2027-01-17"]);
  assert.equal(days[0]!.share, 488_250_000n);
  assert.equal(days[1]!.total, 0n);
  assert.equal(days[2]!.block, days[2]!.total);
});

test("CSV: header, oldest first, exact amounts, quoted text, no formula injection", () => {
  const csv = earningsCsv(earningRows(rewards), me);
  const lines = csv.split("\r\n");
  assert.equal(lines[0], "date_utc,time_utc,block_height,type,amount_swnm,amount_cygnets,reference,address");
  assert.equal(lines[1], '2027-01-15,08:00:00,10,"Share payout",3.255,325500000,"2 shares","dswnm1me"');
  assert.equal(lines.at(-2), `2027-01-17,08:00:00,12,"Block reward",2.7900001,279000010,"${"ab".repeat(32)}","dswnm1me"`);
  assert.equal(lines.at(-1), "", "ends with CRLF");
  const evil = earningsCsv([{ timestamp: day, height: 1, kind: "share", amount: 1n, reference: "=HYPERLINK(1)" }], me);
  assert.match(evil, /"'=HYPERLINK\(1\)"/);
  assert.equal(earningsCsv([], me), "date_utc,time_utc,block_height,type,amount_swnm,amount_cygnets,reference,address\r\n");
});

test("a public note is shown as text only when it is plain text", () => {
  assert.equal(memoText("6c6f63616c2074657374"), "local test");
  assert.equal(memoText("c3a9"), "é");
  assert.equal(memoText(""), null);
  assert.equal(memoText(null), null);
  // A direction override, a control character and bytes that are not UTF-8 stay as hex: they could disguise what is on screen.
  assert.equal(memoText("e280ae"), "0xe280ae");
  assert.equal(memoText("0a"), "0x0a");
  assert.equal(memoText("ff00"), "0xff00");
});
