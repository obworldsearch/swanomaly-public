// Regenerates lib/brand-files.ts from the brand folder: the logos the media page offers (the web build cannot read files outside the app at run time).
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const FILES = [
  "wordmark/swanomaly-logo-on-ink.svg",
  "wordmark/swanomaly-logo-on-paper.svg",
  "wordmark/png/swanomaly-logo-on-ink@2x.png",
  "wordmark/png/swanomaly-logo-on-paper@2x.png",
  "symbol/swanomaly-symbol-on-ink.svg",
  "symbol/swanomaly-symbol-on-paper.svg",
  "token/swnm-token.svg",
  "token/png/swnm-token-256.png",
  "token/png/swnm-token-512.png",
];
const entries = FILES.map((f) => {
  const name = f.split("/").pop().replace("@2x", "-2x");
  return `  { name: ${JSON.stringify(name)}, source: ${JSON.stringify(f)}, base64: ${JSON.stringify(readFileSync(join(here, "../../../brand", f)).toString("base64"))} },\n`;
});
writeFileSync(
  join(here, "../lib/brand-files.ts"),
  "// The logos of the media page, generated from the brand folder. A test (test/brand.test.ts) fails when the two differ.\n" +
    "// To refresh: node apps/web/scripts/sync-brand.mjs\n" +
    "export interface BrandFile {\n  name: string;\n  /** Path in the brand folder. */\n  source: string;\n  base64: string;\n}\n" +
    `export const BRAND_FILES: readonly BrandFile[] = [\n${entries.join("")}];\n`,
);
console.log("lib/brand-files.ts written");
