import assert from "node:assert/strict";
import { test } from "node:test";

import { addressPrefix, deviceLockHelp, networkLine, receiveLead, recipientHint } from "../src/words.ts";

test("the prefix a person sees is the one of the network", () => {
  assert.equal(addressPrefix("mainnet"), "swnm1");
  assert.equal(addressPrefix("testnet"), "tswnm1");
  assert.equal(addressPrefix("devnet"), "dswnm1");
});

test("only the mainnet is called the mainnet", () => {
  assert.equal(networkLine("mainnet"), "Network: mainnet. Addresses start with swnm1.");
  assert.match(networkLine("testnet"), /not the mainnet; addresses start with tswnm1/);
  assert.match(recipientHint("mainnet"), /starting with swnm1\./);
  assert.match(recipientHint("testnet"), /testnet address, starting with tswnm1/);
  assert.equal(receiveLead("testnet"), "Share this address to get paid. Only send testnet SWNM to it.");
});

test("the device lock says what a phone without a fingerprint can do", () => {
  assert.match(deviceLockHelp(false, true), /opens without asking/);
  assert.match(deviceLockHelp(true, true), /fingerprint or face/);
  assert.match(deviceLockHelp(true, false), /Payments still ask/);
});
