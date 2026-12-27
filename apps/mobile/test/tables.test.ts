import assert from "node:assert/strict";
import { test } from "node:test";

import { LAUNCH_TABLES, tableGroup, tableLabel, tableName, trainingOnlyNote } from "../src/tables.ts";

test("the seven launch tables carry the labels the project states", () => {
  assert.deepEqual(LAUNCH_TABLES.map(tableLabel), ["ATM-03", "ATM-04", "SWX-01", "SWX-04", "SPA-06", "FIN-01", "PHY-12"]);
  assert.equal(new Set(LAUNCH_TABLES).size, 7);
});

test("an id outside the families keeps a plain name, never a made-up label", () => {
  assert.equal(tableLabel(5), null);
  assert.equal(tableLabel(0), null);
  assert.equal(tableLabel(900_000), null);
  assert.equal(tableName(5), "table 5");
  assert.equal(tableName(9004), "SWX-04");
});

test("groups follow the family: space weather is space, finance is economy", () => {
  assert.equal(tableGroup(9001), "space");
  assert.equal(tableGroup(15001), "economy");
  assert.equal(tableGroup(1003), "earth");
  assert.equal(tableGroup(3), null);
});

test("the training-only note appears only when the API reports such a model", () => {
  assert.equal(trainingOnlyNote([{ code: "ATM-03" }, { code: "ATM-04", training_only: false }]), null);
  assert.match(trainingOnlyNote([{ code: "SPA-10", training_only: true }]) ?? "", /^SPA-10 is training only.*eight AI training tasks for seven mined tables\.$/);
});

