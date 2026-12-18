// QR payloads (§17.4): addresses of this network, payment links, pairing codes, nothing else.
import assert from "node:assert/strict";
import { test } from "node:test";

import { parseScan } from "../src/scan.ts";

const A = "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn";

test("addresses and payment links of this network", () => {
  assert.deepEqual(parseScan(A, "devnet"), { kind: "address", address: A, amount: undefined });
  assert.deepEqual(parseScan(` ${A.toUpperCase()} `, "devnet"), { kind: "address", address: A, amount: undefined });
  assert.deepEqual(parseScan(`swanomaly:${A}?amount=12.5`, "devnet"), { kind: "address", address: A, amount: "12.5" });
  assert.deepEqual(parseScan(`swanomaly:${A}?amount=1e9`, "devnet"), { kind: "address", address: A, amount: undefined }, "odd amounts are dropped");
});

test("another network, junk and pairing codes", () => {
  assert.equal(parseScan(A, "testnet").kind, "unknown");
  assert.equal(parseScan("https://evil.example/?a=1", "devnet").kind, "unknown");
  assert.equal(parseScan("dswnm1short", "devnet").kind, "unknown");
  assert.equal(parseScan(`${A.slice(0, -1)}b`, "devnet").kind, "unknown", "b is not in the Bech32 alphabet");
  assert.equal(parseScan(`${A.slice(0, -1)}q`, "devnet").kind, "address", "the checksum is checked when the address is decoded for sending");
  const code = "swanomaly-pair:v1:00112233445566778899aabbccddeeff:psk:ws://127.0.0.1:38560";
  assert.deepEqual(parseScan(code, "devnet"), { kind: "pairing", code });
});

test("hybrid addresses (version 0x01) are scanned like classical ones", () => {
  const H = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh";
  assert.deepEqual(parseScan(H, "devnet"), { kind: "address", address: H, amount: undefined });
  assert.deepEqual(parseScan(`swanomaly:${H}?amount=2`, "devnet"), { kind: "address", address: H, amount: "2" });
  assert.equal(parseScan(H, "testnet").kind, "unknown", "another network");
});
