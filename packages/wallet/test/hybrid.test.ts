// Hybrid Ed25519 + ML-DSA-65 keys and signatures (ADR 0134): shared vector with the Rust node, and the
// rules both languages must agree on (both halves required, no stripping, scheme tags).
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CHAIN_ID,
  ML_DSA_65_PUBLIC_KEY_LEN,
  ML_DSA_65_SIGNATURE_LEN,
  accountKey,
  addressBytes,
  decodeAddress,
  encodeAddress,
  hybridAddressBytes,
  hybridKeyPairFor,
  hybridKeyPairOf,
  hybridPublicKey,
  keyPairOf,
  minimumFee,
  signHybrid,
  signTransfer,
  taggedHash,
  toHex,
  transactionId,
  verifyHybrid,
  wipeKeys,
} from "../src/index.ts";

const seed = (n: number) => new Uint8Array(32).fill(n);
const hybridAddress = (k: ReturnType<typeof hybridKeyPairOf>) => hybridAddressBytes(k.ed25519.publicKey, k.mlDsa.publicKey);

// Shared with swanomaly-crypto's `wallet_hybrid_cross_vector` test: address, id, length, hash of every byte.
const RUST = "dswnm1q8c08zph7683rfnmxvvyflfft89gvfk9x52zhaxh fa2a25e07d45e8667998017ac7e14685be46c70dadfd89bad755fd3f7a9861f1 5441 b508031bb9f7d91c6b98ecdda5b58f77656de6d4f7f65dd354074d1e977f052b";

test("a hybrid transfer matches the Rust node byte for byte", () => {
  const key = hybridKeyPairOf(seed(7));
  const to = decodeAddress("dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q", "devnet");
  const tx = {
    chainId: CHAIN_ID.devnet,
    sender: hybridAddress(key),
    nonce: 5n,
    fee: 1230n,
    to,
    amount: 123456789n,
    memo: new TextEncoder().encode("hi"),
  };
  const signed = signTransfer(tx, key, { deterministic: true });
  const got = [
    encodeAddress(hybridAddress(key), "devnet"),
    toHex(transactionId(tx)),
    String(signed.length),
    toHex(taggedHash("test/hybrid-vector", signed)),
  ].join(" ");
  assert.equal(got, RUST);
  // The fee rule is the same: size times 10 cygnets.
  assert.equal(minimumFee(tx, "hybrid"), BigInt(signed.length) * 10n);
});

test("sizes of the design page", () => {
  const key = hybridKeyPairOf(seed(7));
  assert.equal(key.mlDsa.publicKey.length, ML_DSA_65_PUBLIC_KEY_LEN);
  const sig = signHybrid(key, new Uint8Array(32), { deterministic: true });
  assert.equal(sig.mlDsa.length, ML_DSA_65_SIGNATURE_LEN);
  assert.equal(sig.ed25519.length, 64);
  // key index (1) + tagged key (1 + 32 + 1952) + tagged signature (1 + 64 + 3309) = 5,360 bytes.
  assert.equal(1 + (1 + 32 + ML_DSA_65_PUBLIC_KEY_LEN) + (1 + 64 + ML_DSA_65_SIGNATURE_LEN), 5360);
});

test("both halves are required and neither alone is enough", () => {
  const key = hybridKeyPairOf(seed(7));
  const message = new Uint8Array(32).fill(9);
  const sig = signHybrid(key, message, { deterministic: true });
  const pub = hybridPublicKey(key);
  assert.ok(verifyHybrid(pub, message, sig));
  const badEd = { ...sig, ed25519: Uint8Array.from(sig.ed25519, (b, i) => (i === 3 ? b ^ 1 : b)) };
  const badMl = { ...sig, mlDsa: Uint8Array.from(sig.mlDsa, (b, i) => (i === 200 ? b ^ 1 : b)) };
  assert.equal(verifyHybrid(pub, message, badEd), false);
  assert.equal(verifyHybrid(pub, message, badMl), false);
  assert.equal(verifyHybrid(pub, new Uint8Array(32).fill(10), sig), false, "another message");
  const other = hybridPublicKey(hybridKeyPairOf(seed(8)));
  assert.equal(verifyHybrid(other, message, sig), false, "another key");
  assert.equal(verifyHybrid({ ...pub, mlDsa: pub.mlDsa.slice(1) }, message, sig), false, "short key");
});

test("one seed gives both keys, a version 1 address, and it is not the Ed25519 address", () => {
  const a = hybridKeyPairOf(seed(7));
  const b = hybridKeyPairOf(seed(7));
  assert.deepEqual(a.mlDsa.publicKey, b.mlDsa.publicKey);
  assert.equal(hybridAddress(a)[0], 0x01);
  assert.notDeepEqual(hybridAddress(a), addressBytes(keyPairOf(seed(7)).publicKey));
  // The hybrid address survives a Bech32m round trip on every network.
  for (const network of ["mainnet", "testnet", "devnet"] as const) {
    assert.deepEqual(decodeAddress(encodeAddress(hybridAddress(a), network), network), hybridAddress(a));
  }
});

test("an unknown address version is still refused", () => {
  const bytes = hybridAddress(hybridKeyPairOf(seed(7))).slice();
  bytes[0] = 0x02;
  assert.throws(() => decodeAddress(encodeAddress(bytes, "devnet"), "devnet"), /payload/);
});

test("hedged signatures differ and both verify", () => {
  const key = hybridKeyPairOf(seed(7));
  const message = new Uint8Array(32).fill(1);
  const a = signHybrid(key, message);
  const b = signHybrid(key, message);
  assert.notDeepEqual(a.mlDsa, b.mlDsa);
  assert.ok(verifyHybrid(hybridPublicKey(key), message, a));
  assert.ok(verifyHybrid(hybridPublicKey(key), message, b));
});

test("a session derives its hybrid pair once and shares it between screens", () => {
  const key = keyPairOf(seed(7));
  const a = hybridKeyPairFor(key);
  assert.equal(hybridKeyPairFor(key), a, "same object: one copy of the ML-DSA secret key");
  assert.deepEqual(hybridPublicKey(a), hybridPublicKey(hybridKeyPairOf(seed(7))));
});

test("the secrets are wiped on lock and a later session derives a fresh pair", () => {
  const key = keyPairOf(seed(9));
  const pair = hybridKeyPairFor(key);
  assert.ok(pair.mlDsa.secretKey.some((b) => b !== 0));
  assert.ok(key.secret.some((b) => b !== 0));
  wipeKeys(key);
  assert.ok(pair.mlDsa.secretKey.every((b) => b === 0), "ML-DSA secret key zeroed");
  assert.ok(key.secret.every((b) => b === 0), "Ed25519 secret zeroed");
  // A later session of the same phrase derives a fresh pair, not the wiped one.
  const again = keyPairOf(seed(9));
  const fresh = hybridKeyPairFor(again);
  assert.notEqual(fresh, pair);
  assert.ok(fresh.mlDsa.secretKey.some((b) => b !== 0));
  wipeKeys(again);
});

test("wiping a session that never derived a hybrid pair only zeroes the Ed25519 secret", () => {
  const key = keyPairOf(seed(5));
  wipeKeys(key);
  assert.ok(key.secret.every((b) => b === 0));
});

// The link tool of the testnet program (`swanomaly-link sign --same-words`) pays the hybrid mainnet address that the same 24 words give in a
// mainnet wallet. The strings are pinned in crates/desktop-core/tests/link_cli.rs too: both languages must agree on them.
test("the mainnet hybrid address of the all-'abandon … art' phrase is pinned for the link tool", () => {
  const phrase = `${"abandon ".repeat(23)}art`;
  const addressFor = (index: number) => {
    const h = hybridKeyPairOf(accountKey(phrase, "mainnet", index).secret);
    return encodeAddress(hybridAddressBytes(h.ed25519.publicKey, h.mlDsa.publicKey), "mainnet");
  };
  assert.equal(addressFor(0), "swnm1qxm2k6eyd6hluwg6lzhz99gzz4c8dj9mkvuhwapa");
  assert.equal(addressFor(1), "swnm1q8e27rap5yxlm4a58c4gujhlfkx2673qfupv74lh");
});
