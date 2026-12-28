// The desktop interface is a static build (dist/) that Tauri embeds; `vite` serves it during
// development, against Tauri or the development bridge (ADR 0043).
import { readFileSync } from "node:fs";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const pkg = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")) as { version: string };

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // The version shown in the version screen: the one of package.json.
  // Whether the shell is built with the updater (`--features updater`, off by default, ADR 0070): a build that turns it on
  // also sets SWANOMALY_UPDATER=1, otherwise the screen sends people to the download page and offers no check.
  define: { __APP_VERSION__: JSON.stringify(pkg.version), __UPDATER_BUILT__: JSON.stringify(process.env.SWANOMALY_UPDATER === "1") },
  clearScreen: false,
  // In a browser, commands reach the development bridge through this same-origin proxy.
  server: { host: "127.0.0.1", port: 5173, strictPort: true, proxy: { "/invoke": `http://127.0.0.1:${process.env.MOCK_PORT ?? 5174}` } },
  build: { target: "es2022", outDir: "dist", sourcemap: false },
});
