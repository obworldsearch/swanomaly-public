// A drawing made by a server component can be streamed apart in a hidden <svg style="display:none">, which the CSP of the page refuses:
// every <svg> belongs to a client component.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));

test("every drawing is made by a client component", () => {
  const files = ["app", "components"].flatMap((d) => readdirSync(`${root}${d}`, { recursive: true, encoding: "utf8" }).map((f) => `${d}/${f}`)).filter((f) => f.endsWith(".tsx"));
  assert.ok(files.length > 20);
  const server = files.filter((f) => {
    const src = readFileSync(`${root}${f}`, "utf8");
    return /<svg[\s>]/.test(src.replace(/^\s*(\/\/|\*).*$/gm, "")) && !src.startsWith('"use client"');
  });
  assert.deepEqual(server, []);
});
