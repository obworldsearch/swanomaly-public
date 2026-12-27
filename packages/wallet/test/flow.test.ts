// The send flow's pure checks, shared by the web and mobile wallets: recipient, amount, address chunks, activity names.
import assert from "node:assert/strict";
import { test } from "node:test";

import { otherNetworkMessage,
  accountKey,
  addressLength,
  checkAmount,
  checkRecipient,
  chunkAddress,
  confirmationsOf,
  describeTx,
  deviceLockRequired,
  dueForRebroadcast,
  REBROADCAST_AFTER_MS,
  mergeActivity,
  normalizeAddress,
  stillPending,
  walletAccounts,
} from "../src/index.ts";

const PHRASE = `${"abandon ".repeat(23)}art`;
const accounts = walletAccounts(accountKey(PHRASE, "devnet", 0), "devnet");
const H = accounts.hybrid.address;
const C = accounts.classical.address;

test("a pasted address is accepted in the shapes people paste it, and tells hybrid from classical", () => {
  const h = checkRecipient(H, "devnet");
  assert.ok(h.state === "ok" && h.kind === "hybrid" && h.address === H);
  const c = checkRecipient(`  swanomaly:${C.toUpperCase()}?amount=2 `, "devnet");
  assert.ok(c.state === "ok" && c.kind === "classical" && c.address === C);
  const spaced = checkRecipient(chunkAddress(H).groups.join(" ").replace(/^/, chunkAddress(H).prefix + " "), "devnet");
  assert.ok(spaced.state === "ok" && spaced.address === H, "address typed in groups");
  assert.equal(checkRecipient("   ", "devnet").state, "empty");
  assert.equal(normalizeAddress(" DSWNM1Q 8C0 "), "dswnm1q8c0");
});

test("every refusal says what is wrong and what to do", () => {
  const msg = (t: string, n: "devnet" | "testnet" = "devnet") => {
    const r = checkRecipient(t, n);
    assert.equal(r.state, "invalid");
    return r.state === "invalid" ? r.message : "";
  };
  assert.match(msg(H, "testnet"), /devnet address.*testnet.*starts with tswnm1/);
  assert.match(msg("hello"), /starts with dswnm1/);
  assert.match(msg(H.slice(0, 30)), /cut short/);
  const last = H.slice(-1) === "q" ? "p" : "q";
  assert.match(msg(H.slice(0, -1) + last), /typing error.*checksum/);
  assert.equal(H.length, addressLength("devnet"));
  assert.equal(addressLength("mainnet"), 45);
});

test("an address is chunked in groups of four after its prefix, and the groups put it back together", () => {
  const { prefix, groups } = chunkAddress(H);
  assert.equal(prefix, "dswnm1");
  assert.equal(groups.length, 10);
  assert.ok(groups.every((g) => g.length === 4));
  assert.equal(prefix + groups.join(""), H);
  assert.deepEqual(chunkAddress("swnm1abcdef", 4), { prefix: "swnm1", groups: ["abcd", "ef"] });
});

test("an amount is checked against the balance and the fee, and an unknown balance is never zero", () => {
  const fee = 54_390n;
  assert.deepEqual(checkAmount(null, false, 1000n, fee), { state: "empty" });
  assert.deepEqual(checkAmount(null, true, 1000n, fee), { state: "invalid" });
  assert.deepEqual(checkAmount(100n, true, null, fee), { state: "unknown" });
  assert.deepEqual(checkAmount(1_000_000n, true, 1_000_000n, fee), { state: "too_much", max: 1_000_000n - fee });
  assert.deepEqual(checkAmount(1n, true, 10n, fee), { state: "too_much", max: null });
  assert.deepEqual(checkAmount(1_000_000n - fee, true, 1_000_000n, fee), { state: "ok", amount: 1_000_000n - fee });
});

test("a transaction is named from the wallet's point of view", () => {
  const own = new Set([H, C]);
  const tx = (sender: string, recipient: string | null, kind = "transfer") => ({ id: "x", height: 5, sender, nonce: 1, fee: 10, kind, recipient, amount: 700 });
  assert.deepEqual(describeTx(tx(C, "dswnm1other"), own), { direction: "sent", counterparty: "dswnm1other", delta: -700, title: "Sent" });
  assert.deepEqual(describeTx(tx("dswnm1other", H), own), { direction: "received", counterparty: "dswnm1other", delta: 700, title: "Received" });
  assert.equal(describeTx(tx(C, H), own).direction, "moved");
  assert.equal(describeTx(tx(C, H), own).delta, 0);
  assert.equal(describeTx(tx(C, null, "policy_change"), own).title, "Policy change");
});

test("one history from both accounts: newest first, a payment between them once; confirmations count the block itself", () => {
  const t = (id: string, height: number, nonce: number) => ({ id, height, sender: "a", nonce, fee: 1, kind: "transfer", recipient: "b", amount: 1 });
  const merged = mergeActivity([t("1", 5, 0), t("2", 7, 1)], [t("2", 7, 1), t("3", 7, 2)]);
  assert.deepEqual(merged.map((x) => x.id), ["3", "2", "1"]);
  assert.equal(confirmationsOf(10, 10), 1);
  assert.equal(confirmationsOf(12, 10), 3);
  assert.equal(confirmationsOf(8, 10), 1, "a tip that is behind still counts the block");
  assert.equal(confirmationsOf(null, 10), null);
  const out = [{ id: "a", from: "f", to: "t", amount: 1, fee: 1, at: 0 }, { id: "b", from: "f", to: "t", amount: 1, fee: 1, at: 0 }];
  assert.deepEqual(stillPending(out, [{ id: "a" }]).map((e) => e.id), ["b"]);
});

test("the device lock is on unless it was turned off", () => {
  assert.equal(deviceLockRequired(null), true);
  assert.equal(deviceLockRequired("on"), true);
  assert.equal(deviceLockRequired("off"), false);
});

test("a waiting payment is sent again after a while, only if its signed bytes were kept", () => {
  const entry = { id: "a", from: "x", to: "y", amount: 1, fee: 1, at: 1_000, raw: "00ff" };
  const none = new Map<string, number>();
  assert.deepEqual(dueForRebroadcast([entry], none, 1_000 + REBROADCAST_AFTER_MS - 1), []);
  assert.deepEqual(dueForRebroadcast([entry], none, 1_000 + REBROADCAST_AFTER_MS), [entry]);
  assert.deepEqual(dueForRebroadcast([entry], new Map([["a", 2_000]]), 1_000 + REBROADCAST_AFTER_MS), []);
  const { raw: _raw, ...withoutBytes } = entry;
  assert.deepEqual(dueForRebroadcast([withoutBytes], none, 10 * REBROADCAST_AFTER_MS), []);
});

test("a server of another network is said in plain words; any other failure is not taken for it", () => {
  assert.match(otherNetworkMessage("address prefix does not match the network")!, /another network than this wallet/);
  assert.equal(otherNetworkMessage("invalid bech32m address"), null);
  assert.equal(otherNetworkMessage("unreachable"), null);
});
