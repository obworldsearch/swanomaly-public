// The values of tauri.conf.json that cannot change after the first release without cost to every user.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const conf = JSON.parse(read("../src-tauri/tauri.conf.json")) as {
  identifier: string;
  plugins: { updater: { pubkey: string; endpoints: string[] } };
};

test("the identifier is the one approved for the mainnet (it names the data folders)", () => {
  assert.equal(conf.identifier, "org.swanomaly.miner");
});

test("an update is checked against the mainnet site key, over TLS, on the project's own site", () => {
  const embedded = Buffer.from(conf.plugins.updater.pubkey, "base64").toString("utf8").trim();
  assert.equal(embedded, read("../../../tools/release/keys/swanomaly-release-mainnet.pub").replaceAll("\r", "").trim());
  assert.deepEqual(conf.plugins.updater.endpoints, ["https://swanomaly.org/downloads/latest.json"]);
});
