import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CHAIN_ID,
  accountKey,
  accountPath,
  addressBytes,
  addressOf,
  decodeAddress,
  derive,
  isRecoveryPhrase,
  keyPairOf,
  lockWithPassword,
  masterNode,
  minimumFee,
  newRecoveryPhrase,
  signTransfer,
  toHex,
  transactionId,
  unlock,
  verify,
} from "../src/index.ts";

const hex = (s: string) => Uint8Array.from(s.match(/../g) ?? [], (b) => Number.parseInt(b, 16));

// SLIP-0010, "Test vector 1 for ed25519" (satoshilabs/slips, slip-0010.md).
const SLIP10_SEED = hex("000102030405060708090a0b0c0d0e0f");
const SLIP10: [number[], string, string, string][] = [
  [[], "90046a93de5380a72b5e45010748567d5ea02bbf6522f979e05c0d8d8ca9fffb", "2b4be7f19ee27bbf30c667b642d5f4aa69fd169872f8fc3059c08ebae2eb19e7", "a4b2856bfec510abab89753fac1ac0e1112364e7d250545963f135f2a33188ed"],
  [[0], "8b59aa11380b624e81507a27fedda59fea6d0b779a778918a2fd3590e16e9c69", "68e0fe46dfb67e368c75379acec591dad19df3cde26e63b93a8e704f1dade7a3", "8c8a13df77a28f3445213a0f432fde644acaa215fc72dcdf300d5efaa85d350c"],
  [[0, 1], "a320425f77d1b5c2505a6b1b27382b37368ee640e3557c315416801243552f14", "b1d0bad404bf35da785a64ca1ac54b2617211d2777696fbffaf208f746ae84f2", "1932a5270f335bed617d5b935c80aedb1a35bd9fc1e31acafd5372c30f5c1187"],
  [[0, 1, 2], "2e69929e00b5ab250f49c3fb1c12f252de4fed2c1db88387094a0f8c4c9ccd6c", "92a5b23c0b8a99e37d07df3fb9966917f5d06e02ddbd909c7e184371463e9fc9", "ae98736566d30ed0e9d2f4486a64bc95740d89c7db33f52121f8ea8f76ff0fc1"],
  [[0, 1, 2, 2], "8f6d87f93d750e0efccda017d662a1b31a266e4a6f5993b15f5c1f07f74dd5cc", "30d1dc7e5fc04c31219ab25a27ae00b50f6fd66622f6e9c913253d6511d1e662", "8abae2d66361c879b900d204ad2cc4984fa2aa344dd7ddc46007329ac76c429c"],
  [[0, 1, 2, 2, 1000000000], "68789923a0cac2cd5a29172a475fe9e0fb14cd6adb5ad98a3fa70333e7afa230", "8f94d394a8e8fd6b1bc2f3f49f5c47e385281d5c17e65324b0f62483e37e8793", "3c24da049451555d51a7014a37337aa4e12d41e485abccfa46b47dfb2af54b7a"],
];

test("SLIP-0010 ed25519 test vector 1", () => {
  assert.equal(toHex(masterNode(SLIP10_SEED).chainCode), SLIP10[0]![1]);
  for (const [path, chain, secret, pub] of SLIP10) {
    const node = derive(SLIP10_SEED, path);
    assert.equal(toHex(node.chainCode), chain, `chain code at ${path}`);
    assert.equal(toHex(node.key), secret, `key at ${path}`);
    assert.equal(toHex(keyPairOf(node.key).publicKey), pub, `public key at ${path}`);
  }
});

// Shared with swanomaly-crypto's `wallet_cross_vectors` test: same keys, same transaction.
const RUST = {
  publicKey: "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c",
  sender: "dswnm1qzn5rypcujnzjhzkqj2dv77h90p462sa9stkgdqk",
  recipient: "dswnm1qrfmx8q3ssj6ue7q3jh50dmdf30p6asg3qywmm7q",
  txId: "4be264041112c3bb3f43f1f533b0c321e0adb1f70fa28c1932329f1ad3bf810b",
  signed:
    "0300000000a7419038e4a6295c560494d67bd72bc35d2a1d2c0500000000000000ce040000000000000000d3b31c118425ae67c08caf47b76d4c5e1d76088815cd5b0700000000020000006869010000000000ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c00ae1d96b1e285783d47f20bdb3ed81891d18d8794348370183452a3f764c2d29c24330b825cfec5bb11640986ec3bad8dffe1fc63849d407fdea6c0509dbae504",
};

test("addresses, transaction id and signed bytes match the Rust node", () => {
  const key = keyPairOf(new Uint8Array(32).fill(7));
  const other = keyPairOf(new Uint8Array(32).fill(9));
  assert.equal(toHex(key.publicKey), RUST.publicKey);
  assert.equal(addressOf(key.publicKey, "devnet"), RUST.sender);
  assert.equal(addressOf(other.publicKey, "devnet"), RUST.recipient);
  const tx = {
    chainId: CHAIN_ID.devnet,
    sender: addressBytes(key.publicKey),
    nonce: 5n,
    fee: 1230n,
    to: decodeAddress(RUST.recipient, "devnet"),
    amount: 123456789n,
    memo: new TextEncoder().encode("hi"),
  };
  assert.equal(toHex(transactionId(tx)), RUST.txId);
  const signed = signTransfer(tx, key);
  assert.equal(toHex(signed), RUST.signed);
  assert.equal(minimumFee(tx), BigInt(signed.length) * 10n);
  assert.ok(verify(key.publicKey, transactionId(tx), signed.subarray(signed.length - 64)));
});

// Shared with swanomaly-desktop-core's `phrase_vector` test: BIP-39 seed, SLIP-0010 path, address.
test("the all-'abandon … art' phrase derives the same devnet accounts as the desktop app", () => {
  const phrase = `${"abandon ".repeat(23)}art`;
  const k0 = accountKey(phrase, "devnet", 0);
  assert.equal(toHex(k0.publicKey), "811b322f9c28877bf9f543a8e8db1f3c4fd45a6ccc6cadf315499893d49b8299");
  assert.equal(addressOf(k0.publicKey, "devnet"), "dswnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
  assert.equal(addressOf(accountKey(phrase, "devnet", 1).publicKey, "devnet"), "dswnm1qp02l6w7c309spe8jstl656e8acfdy0ynv5eklm7");
});

// ADR 0159: the mainnet path m/44'/1000000'/0'/0'/i'. The same address is pinned in swanomaly-pool's `the_wallet_derivation_vector` and the desktop core.
test("the mainnet derivation of the all-'abandon … art' phrase is the same in every wallet", () => {
  const phrase = `${"abandon ".repeat(23)}art`;
  const k0 = accountKey(phrase, "mainnet", 0);
  assert.equal(addressOf(k0.publicKey, "mainnet"), "swnm1qqla7s8alywljd5cr9yvsugfcdvzhumjqcnhv6yc");
  assert.notEqual(toHex(k0.publicKey), toHex(accountKey(phrase, "devnet", 0).publicKey));
});

test("address decoding rejects a bad checksum, another network and a bad payload", () => {
  const flipped = RUST.sender.slice(0, -1) + (RUST.sender.endsWith("d") ? "e" : "d");
  assert.throws(() => decodeAddress(flipped, "devnet"), /checksum/);
  assert.throws(() => decodeAddress(RUST.sender, "testnet"), /testnet/);
  assert.throws(() => decodeAddress("dswnm1qqqqqqqqqqqqqqqqqqqq", "devnet"));
  assert.equal(decodeAddress(`  ${RUST.sender} `, "devnet").length, 21);
});

test("recovery phrases are 24 checked words; the mainnet path uses coin type 1000000 (ADR 0159)", () => {
  const phrase = newRecoveryPhrase();
  assert.equal(phrase.split(" ").length, 24);
  assert.ok(isRecoveryPhrase(phrase));
  assert.ok(isRecoveryPhrase(` ${phrase.toUpperCase()}  `));
  assert.ok(!isRecoveryPhrase(`${"abandon ".repeat(23)}abandon`));
  assert.ok(isRecoveryPhrase(`${"abandon ".repeat(23)}art`));
  assert.ok(!isRecoveryPhrase(`${"abandon ".repeat(11)}about`), "12 words are refused");
  assert.deepEqual(accountPath("devnet", 0), [44, 1, 0, 0, 0]);
  assert.deepEqual(accountPath("mainnet", 0), [44, 1000000, 0, 0, 0]);
});

test("the vault round-trips and refuses a wrong password", async () => {
  const phrase = newRecoveryPhrase();
  const small = { t: 1, p: 1, m: 256 }; // fast parameters for the test; the app uses ARGON2_DEFAULT
  const record = await lockWithPassword(phrase, "correct horse battery", small);
  assert.ok(!JSON.stringify(record).includes(phrase), "the phrase is not stored in clear");
  assert.equal(await unlock(record, "correct horse battery"), phrase);
  await assert.rejects(unlock(record, "wrong horse battery!"), /wrong password/);
  await assert.rejects(lockWithPassword(phrase, "short"), /12 characters/);
  const tampered = { ...record, source: { ...record.source, t: 2 } };
  await assert.rejects(unlock(tampered, "correct horse battery"), /wrong password/);
});

test("a memo holds at most 64 bytes, the limit the node enforces (spec §6.13, MEMO_MAX in the consensus parameters)", async () => {
  const { MEMO_MAX, encodeTransfer } = await import("../src/index.ts");
  const zero = new Uint8Array(21);
  const draft = { chainId: 3, sender: zero, nonce: 0n, fee: 0n, to: zero, amount: 1n };
  assert.equal(MEMO_MAX, 64);
  assert.doesNotThrow(() => encodeTransfer({ ...draft, memo: new Uint8Array(64) }));
  assert.throws(() => encodeTransfer({ ...draft, memo: new Uint8Array(65) }), /at most 64 bytes/);
});
