// What the wallet says about the network it is on, and the password meter of the set-up.
import assert from "node:assert/strict";
import { test } from "node:test";

import { addressPrefix, networkLabel, networkNote, passwordStrength } from "../lib/network.ts";

test("every network has a label and the prefix its addresses start with", () => {
  assert.equal(networkLabel("mainnet"), "Mainnet");
  assert.equal(networkLabel("testnet"), "Testnet");
  assert.equal(networkLabel("devnet"), "Devnet");
  assert.equal(addressPrefix("mainnet"), "swnm1");
  assert.equal(addressPrefix("testnet"), "tswnm1");
  assert.equal(addressPrefix("devnet"), "dswnm1");
});

test("the mainnet note speaks of the six simulations and the cap; the testnet note says testnet and twelve tables", () => {
  const main = networkNote("mainnet");
  assert.match(main.body, /six scientific simulations/);
  assert.match(main.body, /20,000,000 SWNM/);
  assert.match(main.body, /advances a small AI model that every full node computes/);
  assert.doesNotMatch(main.body, /testnet/i);
  const test = networkNote("testnet");
  assert.match(test.title, /testnet/i);
  assert.match(test.body, /twelve tables/);
  assert.match(test.body, /not mainnet SWNM/);
  assert.doesNotMatch(networkNote("devnet").body, /\bsix\b|twelve/i);
});

test("the password meter counts characters and never calls a password safe", () => {
  assert.deepEqual(passwordStrength(""), { level: "empty", label: "", filled: 0 });
  assert.deepEqual(passwordStrength("short"), { level: "short", label: "7 more characters to go", filled: 1 });
  assert.equal(passwordStrength("elevenchars").label, "1 more character to go");
  assert.equal(passwordStrength("twelve chars").level, "good");
  assert.equal(passwordStrength("a".repeat(16)).level, "strong");
  // emoji and accents count once each
  assert.equal(passwordStrength("éééééééééééé").level, "good");
});
