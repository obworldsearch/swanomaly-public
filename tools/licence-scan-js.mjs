// §22.3: licence allowlist for every JavaScript dependency of the pnpm workspace, with the same
// allowlist and SPDX evaluator as the Rust scan. Usage (in the dev image):
//   pnpm licenses list --json -r > js-licences.json && node tools/licence-scan-js.mjs js-licences.json
import { readFileSync } from "node:fs";
import { allowed } from "./licence-scan.mjs";

const report = JSON.parse(readFileSync(process.argv[2], "utf8"));
let packages = 0;
let bad = 0;
for (const [licence, list] of Object.entries(report)) {
  for (const p of list) {
    packages += p.versions.length;
    const lic = p.license ?? licence;
    if (!allowed(lic)) {
      console.log(`FAIL ${p.name} ${p.versions.join(", ")}: ${lic || "(no licence field)"}`);
      bad += p.versions.length;
    }
  }
}
console.log(`licence-scan-js: ${packages} package versions, ${bad} failure(s)`);
process.exit(bad ? 1 : 0);
