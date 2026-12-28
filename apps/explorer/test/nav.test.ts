import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { RESEARCH_TABS, SECTIONS, sectionOf } from "../lib/nav.ts";
import { PAGES } from "../lib/palette.ts";
import { pooled, remember } from "@swanomaly/ui/remember";

const app = fileURLToPath(new URL("../app/", import.meta.url));
const has = (href: string) => readdirSync(`${app}${href === "/" ? "" : href.slice(1)}`).includes("page.tsx");

test("every page belongs to one section, and every link of the menus has a page", () => {
  const folders = readdirSync(app, { withFileTypes: true }).filter((d) => d.isDirectory() && !["search", "terminal"].includes(d.name) && readdirSync(`${app}${d.name}`, { recursive: true }).some((f) => String(f).endsWith("page.tsx")));
  for (const d of folders) assert.equal(SECTIONS.filter((s) => s.owns.includes(d.name)).length, 1, d.name);
  for (const { href } of [...SECTIONS, ...RESEARCH_TABS, ...PAGES]) assert.ok(has(href), href);
  assert.equal(sectionOf("/"), "/");
  assert.equal(sectionOf("/address/swnm1x"), "/wallets");
  assert.equal(sectionOf("/search"), null);
});

test("a remembered read is shared, renewed, and keeps its last answer when the source fails", async () => {
  let n = 0;
  let down = false;
  const read = remember(20, async () => {
    n++;
    if (down) throw new Error("down");
    return n;
  });
  assert.deepEqual(await Promise.all([read(), read()]), [1, 1]);
  assert.equal(await read(), 1);
  assert.equal(n, 1);
  down = true;
  await new Promise((r) => setTimeout(r, 30));
  await read();
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(await read(), 1);
  assert.equal(n, 2);
});

test("a pool keeps the order and turns a failure into null", async () => {
  assert.deepEqual(await pooled([1, 2, 3], 2, async (x) => (x === 2 ? Promise.reject(new Error("no")) : x * 10)), [10, null, 30]);
});
