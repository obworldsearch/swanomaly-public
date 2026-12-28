// Writes the 3D scenes as one plain script (window.SwanStage), for the Discovery site: `node packages/ui/build-standalone.mjs <file>`.
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const out = process.argv[2];
if (!out) throw new Error("usage: node packages/ui/build-standalone.mjs <file>");
// rolldown comes with Vite, the build tool of the desktop app
const desktop = createRequire(new URL("../../apps/desktop/package.json", import.meta.url));
const { rolldown } = await import(new URL(`file://${createRequire(desktop.resolve("vite")).resolve("rolldown")}`).href);
const bundle = await rolldown({ input: fileURLToPath(new URL("src/stage/standalone.ts", import.meta.url)) });
await bundle.write({ file: out, format: "iife", name: "SwanStage", minify: true, banner: "/* Swanomaly 3D scenes. Built from packages/ui/src/stage of the Swanomaly repository; do not edit here. */" });
await bundle.close();
