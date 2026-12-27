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

// Permanent once published to a store: an update under another identifier is another app, without the wallet of the first.
test("the app identifier is the founder's, on both systems", () => {
  assert.equal(config.android.package, "org.swanomaly.app");
  assert.equal(config.ios.bundleIdentifier, "org.swanomaly.app");
});

// The APK is downloaded from the website: Android takes it over the installed one only when the version code is not lower.
test("the APK has a version code, and no store-only or remote update feature", () => {
  assert.ok(Number.isInteger(config.android.versionCode) && config.android.versionCode >= 1);
  const manifest = JSON.parse(readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../package.json"), "utf8"));
  for (const name of Object.keys(manifest.dependencies)) {
    assert.doesNotMatch(name, /expo-updates|in-app-update|store-review|in-app-purchase|play-services|firebase/, name);
  }
});
