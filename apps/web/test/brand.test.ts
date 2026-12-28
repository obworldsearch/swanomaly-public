// The media page serves the files of the brand folder byte for byte, and the API page lists every route of the OpenAPI document.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";

import { BRAND_FILES } from "../lib/brand-files.ts";

const read = (p: string) => readFileSync(new URL(p, import.meta.url));

// The public repository does not carry the brand folder: there, nothing to compare with.
const noFolder = !existsSync(new URL("../../../brand", import.meta.url));

test("the logos are those of the brand folder", { skip: noFolder }, () => {
  assert.equal(new Set(BRAND_FILES.map((f) => f.name)).size, BRAND_FILES.length);
  for (const f of BRAND_FILES) assert.equal(f.base64, read(`../../../brand/${f.source}`).toString("base64"), `${f.source}: run node apps/web/scripts/sync-brand.mjs`);
});

test("every logo the page names exists", () => {
  const page = read("../app/brand/page.tsx").toString();
  for (const [name] of page.matchAll(/(swanomaly|swnm)-[a-z0-9-]+\.(svg|png)/g)) assert.ok(BRAND_FILES.some((f) => f.name === name), name);
});

test("the API page lists every public route, and no other", () => {
  const spec = JSON.parse(read("../../../crates/public-api/openapi.json").toString()) as { paths: Record<string, unknown> };
  const page = read("../app/api/page.tsx").toString();
  const listed = [...page.matchAll(/\["(?:GET|POST)", "(\/v1\/[^"]+)"/g)].map((m) => m[1]).sort();
  const known = [...new Set([...Object.keys(spec.paths), "/v1/openapi.json"])].sort();
  assert.deepEqual(listed, known);
});
