// The two accounts of one phrase (ADR 0144 D4): hybrid primary, classical v0 still derivable and spendable.
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CHAIN_ID,
  accountKey,
  addressKind,
  addressOf,
  decodeAddress,
  hybridExplanation,
  keyPairOf,
  minimumFee,
  paymentCost,
  primaryAddress,
  signTransfer,
  spenderFor,
  sweepAmount,
  toHex,
  transactionId,
  verifyHybrid,
  walletAccounts,
  wipeKeys,
  hybridPublicKey,
  signHybrid,
  type HybridKeyPair,
} from "../src/index.ts";

const PHRASE = `${"abandon ".repeat(23)}art`;
// Shared with the desktop core's test (Rust derives the same hybrid address from the same phrase).
const PHRASE_V0 = "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn";

test("a recovery phrase gives the same classical address as before and a hybrid primary address", () => {
  const key = accountKey(PHRASE, "devnet", 0);
  const accounts = walletAccounts(key, "devnet");
  assert.equal(accounts.classical.address, PHRASE_V0, "existing phrases keep their v0 address");
  assert.equal(accounts.classical.address, addressOf(key.publicKey, "devnet"));
  assert.notEqual(accounts.hybrid.address, accounts.classical.address);
  assert.equal(addressKind(accounts.hybrid.bytes), "hybrid");
  assert.equal(addressKind(accounts.classical.bytes), "classical");
  assert.equal(accounts.hybrid.bytes[0], 0x01);
  assert.equal(primaryAddress(key, "devnet"), accounts.hybrid.address);
  // Both texts are valid addresses of the network.
  assert.deepEqual(decodeAddress(accounts.hybrid.address, "devnet"), accounts.hybrid.bytes);
  assert.deepEqual(decodeAddress(accounts.classical.address, "devnet"), accounts.classical.bytes);
  assert.throws(() => decodeAddress(accounts.hybrid.address, "testnet"));
});

test("the hybrid address of the shared Rust and TypeScript vector key is the one the node derives", () => {
  const key = keyPairOf(new Uint8Array(32).fill(7));
  assert.equal(walletAccounts(key, "devnet").hybrid.address, "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh");
});

test("the spender: hybrid signs hybrid, the classical account follows its conversion phase", () => {
  const accounts = walletAccounts(accountKey(PHRASE, "devnet", 0), "devnet");
  const h = spenderFor(accounts, "hybrid", "none");
  assert.equal(h?.scheme, "hybrid");
  assert.deepEqual(h?.sender, accounts.hybrid.bytes);
  const c = spenderFor(accounts, "classical", "none");
  assert.equal(c?.scheme, "ed25519");
  assert.deepEqual(c?.sender, accounts.classical.bytes);
  const converted = spenderFor(accounts, "classical", "hybrid");
  assert.equal(converted?.scheme, "hybrid");
  assert.deepEqual(converted?.sender, accounts.classical.bytes, "converted in place: the v0 address signs with the hybrid key");
  assert.equal(spenderFor(accounts, "classical", "created"), null, "half converted: nothing can sign");
  // The hybrid account is not affected by the phase of the classical one.
  assert.equal(spenderFor(accounts, "hybrid", "created")?.scheme, "hybrid");
});

test("a payment from the hybrid account carries both signatures, a classical one carries Ed25519 only", () => {
  const accounts = walletAccounts(accountKey(PHRASE, "devnet", 0), "devnet");
  const to = decodeAddress(PHRASE_V0, "devnet");
  const draft = (sender: Uint8Array) => ({ chainId: CHAIN_ID.devnet, sender, nonce: 0n, to, amount: 5n, memo: new Uint8Array() });
  const h = spenderFor(accounts, "hybrid", "none")!;
  const hTx = { ...draft(h.sender), fee: minimumFee(draft(h.sender), h.scheme) };
  const hSigned = signTransfer(hTx, h.signer);
  assert.equal(hSigned.length, 5439);
  assert.equal(BigInt(hSigned.length) * 10n, hTx.fee);
  // The sender field is the hybrid address and the key in the record hashes to it.
  assert.equal(hSigned[4], 0x01);
  const c = spenderFor(accounts, "classical", "none")!;
  const cTx = { ...draft(c.sender), fee: minimumFee(draft(c.sender), c.scheme) };
  assert.equal(signTransfer(cTx, c.signer).length, 178);
  assert.equal(cTx.fee, 1780n);
  // The record carries both halves over the transaction id, and both verify.
  const id = transactionId(hTx);
  const sig = signHybrid(h.signer as HybridKeyPair, id, { deterministic: true });
  assert.ok(verifyHybrid(hybridPublicKey(h.signer as HybridKeyPair), id, sig));
  assert.ok(toHex(hSigned).includes(toHex((h.signer as HybridKeyPair).mlDsa.publicKey)), "the record holds the ML-DSA key");
});

test("the fee and size come from the fee rule, and the sentence uses them", () => {
  const h = paymentCost("hybrid", CHAIN_ID.devnet);
  const e = paymentCost("ed25519", CHAIN_ID.devnet);
  assert.equal(h.bytes, 5439);
  assert.equal(h.fee, 54_390n);
  assert.equal(e.bytes, 178);
  assert.equal(e.fee, 1_780n);
  const text = hybridExplanation(h, "0.0005439 SWNM");
  assert.match(text, /about 5\.4 KB/);
  assert.match(text, /about 0\.0005439 SWNM/);
});

test("sweeping an account leaves exactly the fee", () => {
  assert.equal(sweepAmount(1_000_000n, 54_390n), 945_610n);
  assert.equal(sweepAmount(54_390n, 54_390n), null);
  assert.equal(sweepAmount(0n, 1_780n), null);
});

test("locking wipes the ML-DSA secret of the shared pair", () => {
  const key = accountKey(PHRASE, "devnet", 0);
  const accounts = walletAccounts(key, "devnet");
  const secret = accounts.hybrid.keys.mlDsa.secretKey;
  assert.ok(secret.some((b) => b !== 0));
  wipeKeys(key);
  assert.ok(secret.every((b) => b === 0));
});
