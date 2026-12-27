// Per-table activity and the proof panel's steps.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { activeTables, equalWeights, famClass, tableActivity } from "../lib/activity.ts";
import { assemblySchedule, overall, proofSteps } from "../lib/proof.ts";
import { type ProofInput, verifyBlock } from "../lib/verify.ts";

const tables = [
  { table_id: 1003, code: "ATM-03", name: "Extreme rainfall", family: "ATM", status: "active" },
  { table_id: 4001, code: "OCE-01", name: "Rogue waves", family: "OCE", status: "active" },
  { table_id: 4001, code: "OCE-01", name: "Rogue waves", family: "OCE", status: "active" },
  { table_id: 9999, code: "XXX-99", name: "Retired", family: "XXX", status: "retired" },
];

test("blocks are counted per active table, busiest first; the genesis block is not mined", () => {
  const blocks = [
    { height: 0, table_id: 1003 },
    { height: 1, table_id: 4001 },
    { height: 2, table_id: 4001 },
    { height: 3, table_id: 1003 },
    { height: 4, table_id: 7777 },
  ];
  const r = tableActivity(tables, blocks);
  assert.equal(r.window, 4);
  assert.deepEqual(r.rows.map((x) => [x.code, x.blocks, x.share]), [["OCE-01", 2, 0.5], ["ATM-03", 1, 0.25]]);
  assert.equal(r.elsewhere, 1);
  assert.equal(activeTables(tables), 2, "a table with two versions counts once");
});

test("an empty window gives zero shares, not NaN", () => {
  const r = tableActivity(tables, []);
  assert.equal(r.window, 0);
  assert.ok(r.rows.every((x) => x.blocks === 0 && x.share === 0));
});

test("a table id maps to its family colour class", () => {
  assert.equal(famClass(1003), "fam-earth");
  assert.equal(famClass(4001), "fam-water");
  assert.equal(famClass(10001), "fam-energy");
  assert.equal(famClass(999_000), "fam-none");
});

const rust = JSON.parse(readFileSync(new URL("fixtures/share-proof.json", import.meta.url), "utf8")) as { proof: ProofInput };

test("before the browser has checked anything every step it runs is pending", () => {
  const steps = proofSteps(null, { genesis: false });
  assert.deepEqual(steps.map((s) => s.id), ["header", "parent", "work", "replay", "shares", "rewards"]);
  assert.deepEqual(steps.map((s) => s.state), ["pending", "pending", "pending", "replayed", "pending", "pending"]);
  assert.equal(overall(steps), "pending");
});

test("the replay step is never claimed as run in the browser, and a skipped check is not a pass", () => {
  const steps = proofSteps(verifyBlock(rust.proof, null), { genesis: false });
  const replay = steps.find((s) => s.id === "replay");
  assert.equal(replay?.state, "replayed");
  assert.match(replay?.detail ?? "", /cannot run the simulator/);
  assert.equal(steps.find((s) => s.id === "parent")?.state, "skipped", "the parent was not recomputed");
  assert.equal(steps.find((s) => s.id === "header")?.state, "verified");
});

test("one failing check makes the step rejected and the headline rejected", () => {
  const bad = { ...rust.proof, rewards: { ...rust.proof.rewards, winner: rust.proof.rewards.winner + 1 } };
  const steps = proofSteps(verifyBlock(bad, null), { genesis: false });
  assert.equal(steps.find((s) => s.id === "rewards")?.state, "rejected");
  assert.equal(overall(steps), "rejected");
});

test("a headline of verified needs every step the browser runs to have passed", () => {
  const ok = proofSteps(verifyBlock(rust.proof, null), { genesis: false });
  // The Rust fixture's stand-in tickets miss the share target: rejected, never a quiet pass.
  assert.equal(overall(ok), "rejected");
  const clean = ok.map((s) => (s.state === "rejected" ? { ...s, state: "verified" as const } : s));
  assert.equal(overall(clean), "verified");
});

test("the assembly shows one step after the other and settles each a little later", () => {
  const s = assemblySchedule(4, 200, 300);
  assert.deepEqual(s.map((x) => x.appear), [0, 200, 400, 600]);
  assert.deepEqual(s.map((x) => x.settled), [300, 500, 700, 900]);
});

import { stillStars } from "../lib/still.ts";

test("the still constellation puts every block inside the box, brighter when rarer, and is empty without blocks", () => {
  const blocks = [
    { height: 1, table_id: 1003, rarity_bits: "9.00" },
    { height: 2, table_id: 4001, rarity_bits: "11.00" },
    { height: 3, table_id: 10001, rarity_bits: "10.00" },
  ];
  const s = stillStars(blocks);
  assert.equal(s.length, 3);
  assert.ok(s.every((p) => p.x >= 0 && p.x <= 100 && p.y >= 0 && p.y <= 100));
  assert.ok(s[1]!.o > s[0]!.o, "the rarer block is brighter");
  assert.deepEqual(stillStars([]), []);
  assert.deepEqual(stillStars(blocks), s, "the same blocks give the same picture");
});

test("a table of draw weight 0 has no activity row and does not break the equal shares", () => {
  const t = (table_id: number, weight: number) => ({ table_id, code: String(table_id), name: "t", family: "f", status: "active", weight });
  const tables = [t(1003, 100), t(1004, 100), t(8010, 0)];
  assert.equal(equalWeights(tables), true);
  assert.deepEqual(tableActivity(tables, [{ height: 1, table_id: 1003 }]).rows.map((r) => r.tableId), [1003, 1004]);
  assert.equal(activeTables(tables), 3, "the registry still lists it");
});
