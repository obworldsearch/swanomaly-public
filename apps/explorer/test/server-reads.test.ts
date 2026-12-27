// Every server-side read of the public API must be sent on behalf of the visitor (lib/api.ts serverFetch): a plain fetch would put
// all visitors in this server's one rate-limit bucket.
import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const files = (dir: string): string[] =>
  readdirSync(`${root}${dir}`).flatMap((n) => {
    const p = `${dir}/${n}`;
    return statSync(`${root}${p}`).isDirectory() ? files(p) : /\.tsx?$/.test(n) ? [p] : [];
  });

test("server-side reads carry the visitor's address", () => {
  const api = readFileSync(`${root}lib/api.ts`, "utf8");
  assert.ok(api.includes("forwardedFor(await headers())") && api.includes("createClient({ baseUrl, fetch: serverFetch })"));
  for (const f of [...files("app"), ...files("lib"), ...files("components")]) {
    const src = readFileSync(`${root}${f}`, "utf8");
    if (src.startsWith('"use client"') || f === "lib/api.ts" || !src.includes("SWANOMALY_API")) continue;
    if (/fetchAiHistory\(|networkHistory\(|fetch\(`/.test(src)) assert.ok(src.includes("serverFetch"), `${f}: a server-side read without serverFetch`);
    assert.doesNotMatch(src, /[^A-Za-z]fetch\(/, `${f}: a plain fetch`);
  }
});

test("the layout shows the launch banner from the state this server reads", () => {
  const layout = readFileSync(`${root}app/layout.tsx`, "utf8");
  assert.ok(layout.includes("await mainnetState()") && layout.includes("<MainnetBanner initial={mainnet} />"));
});
