// §22.3: licence allowlist for every Rust dependency. Usage:
//   tools/dev.sh cargo metadata --format-version 1 > meta.json && node tools/licence-scan.mjs meta.json
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const ALLOWED = new Set(["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "MPL-2.0",
  // ADR 0004: permissive licences pending licence review.
  "Unicode-3.0", "CC0-1.0", "0BSD", "Unlicense", "BSL-1.0",
  // ADR 0040: Blue Oak Model License (OSI-approved, permissive), pending licence review.
  "BlueOak-1.0.0",
  // ADR 0040: Python Software Foundation licence (OSI-approved, permissive) of `argparse`, a
  // build-time dependency of the SDK generator, pending licence review.
  "Python-2.0",
  // ADR 0040: browser-support data of caniuse-lite (build time, attribution only), pending
  // licence review.
  "CC-BY-4.0",
  // ADR 0046: SIL Open Font Licence of the three typefaces §16.4 names (Space Grotesk, Inter, JetBrains
  // Mono); fonts only.
  "OFL-1.1"]);

// SPDX expression evaluator: OR < AND < WITH, parentheses, legacy "/" as OR.
export function allowed(expression) {
  const tokens = expression.replace(/\//g, " OR ").match(/\(|\)|[^\s()]+/g) ?? [];
  let i = 0;
  const peek = () => tokens[i];
  function primary() {
    if (peek() === "(") { i++; const v = orExpr(); i++; return v; }
    let id = tokens[i++];
    if (peek() === "WITH") { i += 2; } // exceptions never make a licence less permissive
    return ALLOWED.has(id);
  }
  function andExpr() { let v = primary(); while (peek() === "AND") { i++; v = primary() && v; } return v; }
  function orExpr() { let v = andExpr(); while (peek() === "OR") { i++; v = andExpr() || v; } return v; }
  return tokens.length > 0 && orExpr();
}

// Runs only when called directly (licence-scan-js.mjs imports `allowed`).
if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const meta = JSON.parse(readFileSync(process.argv[2], "utf8"));
  let bad = 0;
  for (const p of meta.packages) {
    if (p.source === null) continue; // workspace crates
    const lic = p.license ?? "";
    if (!allowed(lic)) {
      console.log(`FAIL ${p.name} ${p.version}: ${lic || "(no licence field)"}`);
      bad++;
    }
  }
  console.log(`licence-scan: ${meta.packages.length} packages, ${bad} failure(s)`);
  process.exit(bad ? 1 : 0);
}
