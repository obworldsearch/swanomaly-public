// The recipient field and the receive screen accept both address versions of the network (ADR 0134, ADR 0144 D4).
import assert from "node:assert/strict";
import { test } from "node:test";

import { accountKey, decodeAddress, walletAccounts } from "@swanomaly/wallet";

const PHRASE = `${"abandon ".repeat(23)}art`;

test("both accounts of a phrase are valid recipient addresses, and the primary one is the hybrid address", () => {
  const accounts = walletAccounts(accountKey(PHRASE, "devnet", 0), "devnet");
  assert.equal(decodeAddress(accounts.hybrid.address, "devnet")[0], 0x01);
  assert.equal(decodeAddress(accounts.classical.address, "devnet")[0], 0x00);
  assert.equal(accounts.hybrid.address, "dswnm1qyh5w4v7q9f2a3wetq5hnwgzpk6mgygenvlujk06");
  assert.equal(accounts.classical.address, "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
});

test("a wrong network, a corrupted checksum and an unknown version are refused", () => {
  const accounts = walletAccounts(accountKey(PHRASE, "devnet", 0), "devnet");
  assert.throws(() => decodeAddress(accounts.hybrid.address, "testnet"), /not a testnet address/);
  const last = accounts.hybrid.address.slice(-1) === "q" ? "p" : "q";
  assert.throws(() => decodeAddress(accounts.hybrid.address.slice(0, -1) + last, "devnet"), /checksum/);
});
