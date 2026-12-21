// The Android backup must stay off (review finding A-6): the app's data (paired rigs, watch list, settings) must not leave the phone in a cloud
// or adb backup, and permissions the app has no use for are blocked even when a dependency asks for them.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

const config = JSON.parse(readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../app.json"), "utf8")).expo;

test("Android backup is off", () => {
  assert.equal(config.android.allowBackup, false);
});

test("storage, overlay and microphone permissions are blocked", () => {
  const blocked: string[] = config.android.blockedPermissions;
  for (const p of ["READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE", "SYSTEM_ALERT_WINDOW", "RECORD_AUDIO"]) {
    assert.ok(blocked.includes(`android.permission.${p}`), p);
  }
});
