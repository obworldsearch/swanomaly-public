// What the wallet screens say about the hybrid and the classical account (ADR 0144, decision D4).
import assert from "node:assert/strict";
import { test } from "node:test";

import { swnm } from "@swanomaly/ui";

import type { Tx } from "../src/commands.ts";
import { classicalHasFunds, directionOf, hybridSentence, kilobytes, mergeHistory, signedAmount } from "../src/wallet-view.ts";

const HYBRID = "dswnm1qyh5w4v7q9f2a3wetq5hnwgzpk6mgygenvlujk06";
const CLASSICAL = "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn";
const OTHER = "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q";

const tx = (id: string, height: number, sender: string, recipient: string | null): Tx => ({ id, height, sender, fee: 1, kind: "transfer", recipient, amount: 10 });

test("the hybrid sentence takes its size and fee from the core, nothing typed", () => {
  // The core's figures for an empty-memo hybrid payment (consensus fee rule: 10 cygnets per byte).
  const text = hybridSentence({ bytes: 5_439 }, swnm(54_390));
  assert.match(text, /^Hybrid means every payment is signed with two keys, Ed25519 and the quantum-resistant ML-DSA-65/);
  assert.match(text, /a payment is about 5\.4 KB, so its network fee is about 0\.0005439 SWNM\.$/);
  assert.match(hybridSentence({ bytes: 6_000 }, swnm(60_000)), /about 6\.0 KB.*about 0\.0006 SWNM/);
  assert.equal(kilobytes(178), "0.2 KB");
});

test("funds on the classical address are reported, never hidden", () => {
  const acct = (balance: number) => ({ address: CLASSICAL, balance, spendable: balance, nonce: 0 });
  assert.equal(classicalHasFunds(null), false);
  assert.equal(classicalHasFunds({ account: acct(0), history: [] }), false);
  assert.equal(classicalHasFunds({ account: acct(1), history: [] }), true);
});

test("the history of both accounts is one list, newest first, a move between them shown once", () => {
  const move = tx("m", 5, CLASSICAL, HYBRID);
  const merged = mergeHistory([tx("a", 3, OTHER, HYBRID), move], [tx("b", 9, CLASSICAL, OTHER), move]);
  assert.deepEqual(merged.map((t) => t.id), ["b", "m", "a"]);
  assert.deepEqual(mergeHistory([tx("a", 1, OTHER, HYBRID)], null).map((t) => t.id), ["a"]);
});

test("directions and signs follow the wallet's two own addresses", () => {
  const own = [HYBRID, CLASSICAL];
  assert.equal(directionOf(tx("1", 1, OTHER, HYBRID), own), "Received");
  assert.equal(directionOf(tx("2", 1, CLASSICAL, OTHER), own), "Sent");
  assert.equal(directionOf(tx("3", 1, CLASSICAL, HYBRID), own), "Moved");
  assert.equal(signedAmount("Sent", "5 SWNM"), "−5 SWNM");
  assert.equal(signedAmount("Received", "5 SWNM"), "+5 SWNM");
  assert.equal(signedAmount("Moved", "5 SWNM"), "5 SWNM");
});
