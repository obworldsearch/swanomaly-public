// After `expo export --platform web`: Metro bundles the Fontsource CSS but not the font files it
// points to (./files/*.woff2); copy them next to the bundled CSS (ADR 0046).
import { cpSync, existsSync, mkdirSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";

const require = createRequire(import.meta.url);
const out = "dist/_expo/static/css/files";
mkdirSync(out, { recursive: true });
let n = 0;
for (const pkg of ["@fontsource-variable/space-grotesk", "@fontsource-variable/jetbrains-mono"]) {
  const files = join(dirname(require.resolve(`${pkg}/package.json`)), "files");
  if (!existsSync(files)) continue;
  for (const f of readdirSync(files).filter((x) => x.endsWith(".woff2"))) {
    cpSync(join(files, f), join(out, f));
    n += 1;
  }
}
console.log(`copied ${n} font files`);
