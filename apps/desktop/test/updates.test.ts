// A build without the updater must not offer an update check: every one of them would fail (ADR 0070).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { UPDATER_BUILT } from "../src/version.ts";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

test("without a build flag no updater is assumed, as in the default shell features", () => {
  assert.equal(UPDATER_BUILT, false);
  const features = /\[features\]([\s\S]*?)\n\[/.exec(read("../src-tauri/Cargo.toml"))?.[1] ?? "";
  assert.ok(features.includes("updater ="), "the shell still has the feature");
  assert.ok(!/^default\s*=.*updater/m.test(features), "the shell turned the updater on: the interface must follow (vite.config.ts)");
});

test("the screen shows the check only in a build with the updater", () => {
  const screen = read("../src/Updates.tsx");
  assert.ok(screen.indexOf("!UPDATER_BUILT ?") < screen.indexOf("commands.updateCheck()"), "the check sits behind the flag");
  assert.ok(screen.includes('t("desktop.updates.manual")'));
});
