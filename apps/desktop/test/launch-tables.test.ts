// The seven launch tables: their ids, codes and credits are the chain's; the wording keeps the reserves and the non-endorsement.
import assert from "node:assert/strict";
import { test } from "node:test";

import { LAUNCH_TABLES, LAUNCH_TABLE_IDS, launchFamily, launchTable, tableLabel } from "../src/launch-tables.ts";

test("there are seven launch tables, with the ids and codes of the mainnet", () => {
  assert.equal(LAUNCH_TABLES.length, 7);
  assert.deepEqual(LAUNCH_TABLE_IDS, [1003, 1004, 9001, 9004, 8006, 15001, 23012]);
  assert.deepEqual(
    LAUNCH_TABLES.map((t) => t.code),
    ["ATM-03", "ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"],
  );
  assert.equal(new Set(LAUNCH_TABLE_IDS).size, 7);
});

test("each table sits in the family its id says, and the family code is the start of its code", () => {
  for (const t of LAUNCH_TABLES) assert.equal(launchFamily(t.id)?.code, t.code.slice(0, 3), t.code);
});

test("every table with real data says it is not endorsed, and the Kepler task repeats its reserves", () => {
  for (const t of LAUNCH_TABLES) assert.match(t.credit, /(not|neither) (endorse|endorses)|do not endorse|does not endorse|Neither/i, t.code);
  const kepler = launchTable(9004)!;
  assert.equal(kepler.task, "vetting");
  assert.match(kepler.reserve ?? "", /not a forecast/);
  assert.match(kepler.reserve ?? "", /held out at random/);
  assert.equal(launchTable(8006)!.task, "vetting");
  assert.equal(launchTable(23012)!.task, "correlation");
});

test("no public wording of the tables says discovery, calibration or a date", () => {
  const all = JSON.stringify(LAUNCH_TABLES);
  assert.doesNotMatch(all, /discover|calibrat|20\d\d-\d\d-\d\d/i);
});

test("a table is called by its name and code, and an unknown one by its id", () => {
  assert.equal(tableLabel(1003), "Extreme rainfall (ATM-03)");
  assert.equal(tableLabel(3011), "Table 3011");
  assert.equal(launchTable(null), null);
  assert.equal(launchTable(4242), null);
});
