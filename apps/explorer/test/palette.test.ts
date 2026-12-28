// The command palette: what a query means and the order of the results.
import assert from "node:assert/strict";
import { test } from "node:test";

import { buildResults, fuzzyScore, moveActive, PAGES, rank, type PaletteContext } from "../lib/palette.ts";

const tables = [
  { table_id: 1003, code: "ATM-03", name: "Extreme rainfall", family: "ATM" },
  { table_id: 1004, code: "ATM-04", name: "Tropical cyclone intensity", family: "ATM" },
  { table_id: 4001, code: "OCE-01", name: "Rogue waves", family: "OCE" },
  { table_id: 10001, code: "ENE-01", name: "Cascading blackout", family: "ENE" },
  { table_id: 15001, code: "FIN-01", name: "Market crash", family: "FIN" },
];
const ctx: PaletteContext = { tables, recent: [4812, 4811, 4810, 4809, 4808, 4807], tip: 4812 };

test("fuzzy scores: exact, prefix, word start, substring, then letters in order", () => {
  assert.equal(fuzzyScore("rogue waves", "Rogue waves"), 100);
  assert.equal(fuzzyScore("rog", "Rogue waves"), 80);
  assert.equal(fuzzyScore("wav", "Rogue waves"), 60);
  assert.equal(fuzzyScore("gue", "Rogue waves"), 40);
  assert.ok(fuzzyScore("rogwav", "Rogue waves") >= 14, "letters in order and close together still match");
  assert.equal(fuzzyScore("rain", "Tropical cyclone intensity"), 0, "letters scattered over the text do not");
  assert.equal(fuzzyScore("atm", "Mathematics and records"), 0, "a code typed in full does not match letters spread over a word");
  assert.equal(fuzzyScore("zzz", "Rogue waves"), 0);
  assert.equal(fuzzyScore("", "Rogue waves"), 0);
  assert.equal(fuzzyScore("ÉXTREME", "extreme rainfall"), 80, "case and accents do not matter");
  assert.ok(fuzzyScore("rog", "Rogue waves") > fuzzyScore("wav", "Rogue waves"));
});

test("rank keeps the better match first and the input order for equal scores", () => {
  const got = rank("atm", tables, (t) => [t.code, t.name]).map((t) => t.code);
  assert.deepEqual(got, ["ATM-03", "ATM-04"]);
  assert.deepEqual(rank("rain", tables, (t) => [t.name]).map((t) => t.code), ["ATM-03"]);
});

test("a height goes to its block first, then to known heights that start the same way", () => {
  const r = buildResults("481", ctx);
  assert.equal(r[0]?.href, "/block/481");
  assert.equal(r[0]?.hint, "Block height");
  assert.deepEqual(r.slice(1, 4).map((e) => e.href), ["/block/4812", "/block/4811", "/block/4810"]);
});

test("a height above the tip says it is not mined yet instead of failing silently", () => {
  const r = buildResults("999999", ctx);
  assert.equal(r[0]?.href, "/block/999999");
  assert.match(r[0]?.hint ?? "", /Not mined yet/);
  assert.equal(buildResults("999999", { ...ctx, tip: null })[0]?.hint, "Block height");
});

test("a 64-hex value is offered as a block and as a transaction until a lookup says which", () => {
  const hash = "AB".repeat(32);
  const both = buildResults(hash, ctx);
  assert.deepEqual(both.slice(0, 2).map((e) => e.href), [`/block/${"ab".repeat(32)}`, `/tx/${"ab".repeat(32)}`]);
  assert.deepEqual(buildResults(hash, { ...ctx, resolved: "transaction" }).slice(0, 1).map((e) => e.kind), ["transaction"]);
  assert.deepEqual(buildResults(hash, { ...ctx, resolved: "block" }).slice(0, 1).map((e) => e.kind), ["block"]);
  const none = buildResults(hash, { ...ctx, resolved: "none" })[0];
  assert.match(none?.hint ?? "", /Nothing found/);
});

test("an address goes to its page", () => {
  const a = "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn";
  const r = buildResults(a, ctx);
  assert.equal(r[0]?.href, `/address/${a}`);
  assert.equal(r[0]?.kind, "address");
});

test("a table code goes to the table; a typo in the code still finds tables by name", () => {
  assert.equal(buildResults("atm3", ctx)[0]?.href, "/tables/ATM-03");
  assert.equal(buildResults("ene-01", ctx)[0]?.label, "ENE-01 Cascading blackout");
  const byName = buildResults("market", ctx);
  assert.equal(byName[0]?.href, "/tables/FIN-01");
  assert.ok(byName[0]?.fam?.startsWith("fam-"));
  assert.equal(buildResults("rogue", ctx)[0]?.label, "OCE-01 Rogue waves");
});

test("words find pages as well as tables", () => {
  const r = buildResults("verify", ctx);
  assert.equal(r.find((e) => e.kind === "page")?.href, "/terminal");
  assert.equal(buildResults("tokenomics", ctx)[0]?.href, "/supply");
});

test("an empty query offers the latest blocks, then every page", () => {
  const r = buildResults("   ", ctx);
  assert.equal(r[0]?.hint, "The latest block");
  assert.equal(r[0]?.href, "/block/4812");
  assert.equal(r.filter((e) => e.kind === "block").length, 5);
  assert.equal(r.filter((e) => e.kind === "page").length, PAGES.length);
  assert.deepEqual(buildResults("", { tables: [], recent: [], tip: null }).map((e) => e.kind), Array(PAGES.length).fill("page"));
});

test("a query that means nothing gives no result instead of a wrong one", () => {
  assert.deepEqual(buildResults("qqqqzzzz", ctx), []);
  assert.deepEqual(buildResults("<script>", ctx), []);
});

test("the highlighted option wraps around and starts at either end", () => {
  assert.equal(moveActive(-1, 1, 5), 0);
  assert.equal(moveActive(-1, -1, 5), 4);
  assert.equal(moveActive(4, 1, 5), 0);
  assert.equal(moveActive(0, -1, 5), 4);
  assert.equal(moveActive(2, 1, 5), 3);
  assert.equal(moveActive(0, 1, 0), -1);
});
