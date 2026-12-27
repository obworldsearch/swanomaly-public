// Launch values of a build: the network is a build setting, the mainnet stays closed until its API is set.
import assert from "node:assert/strict";
import { test } from "node:test";

import { MAINNET_API, buildNetwork, closedReason, defaultApi } from "../src/launch.ts";

test("the build network is devnet unless a known name is set; a typo is an error", () => {
  assert.equal(buildNetwork(undefined), "devnet");
  assert.equal(buildNetwork(""), "devnet");
  assert.equal(buildNetwork(" Mainnet "), "mainnet");
  assert.equal(buildNetwork("testnet"), "testnet");
  assert.throws(() => buildNetwork("main-net"), /Unknown network "main-net"/);
});

test("each network starts on its own API; the browser build uses its own origin", () => {
  assert.equal(defaultApi("devnet", false), "http://10.0.2.2:38550");
  assert.equal(defaultApi("testnet", false), "https://api.swanomaly.org");
  assert.equal(defaultApi("mainnet", false, "https://api.example.org"), "https://api.example.org");
  assert.equal(defaultApi("mainnet", false, null), "", "no address is invented for a closed mainnet");
  assert.equal(defaultApi("mainnet", true, "https://api.example.org"), "");
});

test("only a devnet build can be pointed at another server when it is built", () => {
  assert.equal(defaultApi("devnet", false, undefined, "http://127.0.0.1:38550"), "http://127.0.0.1:38550");
  assert.equal(defaultApi("devnet", false, undefined, "  "), "http://10.0.2.2:38550");
  assert.equal(defaultApi("testnet", false, undefined, "http://192.0.2.1:38550"), "https://api.swanomaly.org");
  assert.equal(defaultApi("mainnet", false, "https://api.example.org", "http://192.0.2.1:38550"), "https://api.example.org");
});

test("the mainnet is closed until its API is set, the other networks never are", () => {
  assert.match(closedReason("mainnet", null)!, /not open in this version/);
  assert.equal(closedReason("mainnet", "https://api.example.org"), null);
  assert.equal(closedReason("testnet", null), null);
  assert.equal(closedReason("devnet", null), null);
  assert.equal(MAINNET_API === null || MAINNET_API.startsWith("https://"), true, "a mainnet API, once set, is https");
});
