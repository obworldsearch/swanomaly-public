// Conversion of an Ed25519 account to a hybrid key without moving funds (ADR 0134, section 7 of the
// design page): the two policy transactions, byte for byte as the Rust node builds them.
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CHAIN_ID,
  addressBytes,
  conversionPolicies,
  hybridKeyPairOf,
  keyPairOf,
  minimumPolicyChangeFee,
  policyChangeId,
  signPolicyChange,
  taggedHash,
  toHex,
} from "../src/index.ts";

const seed = (n: number) => new Uint8Array(32).fill(n);

// Shared with swanomaly-crypto's `wallet_conversion_cross_vector` test: id, length, hash of every byte, per transaction.
const RUST =
  "f7b12bb4df512836344e16ab9fe88a7b07f82da643032289ef047d218a7cd0cc 7532 d07253aec0a8c84e5f7c424967f89edd3cb2582efc7cff908350732824e0bcd5|74287f13d967306aa7ac85d205059c06671a3633ae5d3bd568af36389e6f43d4 7499 7a5c048ca033ed3279ce243c0d164561a080ecd48bf9d8139147d178e39c1a54";

test("the two conversion transactions match the Rust node byte for byte", () => {
  const own = keyPairOf(seed(7));
  const hybrid = hybridKeyPairOf(seed(7));
  const sender = addressBytes(own.publicKey);
  const { create, update } = conversionPolicies(own, hybrid);
  const make = (nonce: bigint, kind: "create" | "update", policy: typeof create) => {
    const tx = { chainId: CHAIN_ID.devnet, sender, nonce, fee: 1230n, kind, policy };
    const signed = signPolicyChange(tx, [{ index: 0, signer: own }, { index: 1, signer: hybrid }], { deterministic: true });
    return `${toHex(policyChangeId(tx))} ${signed.length} ${toHex(taggedHash("test/conversion-vector", signed))}`;
  };
  assert.equal([make(0n, "create", create), make(1n, "update", update)].join("|"), RUST);
});

test("the conversion keeps the account address and its fee is the size rule", () => {
  const own = keyPairOf(seed(7));
  const hybrid = hybridKeyPairOf(seed(7));
  const { create } = conversionPolicies(own, hybrid);
  const tx = { chainId: CHAIN_ID.devnet, sender: addressBytes(own.publicKey), nonce: 0n, kind: "create" as const, policy: create };
  const fee = minimumPolicyChangeFee(tx, ["ed25519", "hybrid"]);
  const signed = signPolicyChange({ ...tx, fee }, [{ index: 0, signer: own }, { index: 1, signer: hybrid }], { deterministic: true });
  assert.equal(fee, BigInt(signed.length) * 10n);
  // About 0.0007 SWNM per step: two transactions of 7.5 KB.
  assert.ok(fee > 70_000n && fee < 80_000n, String(fee));
});

test("signer indexes must strictly increase", () => {
  const own = keyPairOf(seed(7));
  const hybrid = hybridKeyPairOf(seed(7));
  const { create } = conversionPolicies(own, hybrid);
  const tx = { chainId: CHAIN_ID.devnet, sender: addressBytes(own.publicKey), nonce: 0n, fee: 1230n, kind: "create" as const, policy: create };
  assert.throws(() => signPolicyChange(tx, [{ index: 1, signer: hybrid }, { index: 0, signer: own }]), /increase/);
  assert.throws(() => signPolicyChange(tx, []), /signers/);
});

import { conversionPhase } from "../src/index.ts";

test("the conversion phase comes from the policy flag and the account's own transactions", () => {
  assert.equal(conversionPhase(false, []), "none");
  assert.equal(conversionPhase(false, [{ kind: "multisig_create", nonce: 0 }]), "none");
  const created = [{ kind: "transfer", nonce: 0 }, { kind: "multisig_create", nonce: 1 }];
  assert.equal(conversionPhase(true, created), "created");
  assert.equal(conversionPhase(true, [...created, { kind: "multisig_update", nonce: 2 }]), "hybrid");
  // The order of the list does not matter: the nonces do.
  assert.equal(conversionPhase(true, [{ kind: "multisig_update", nonce: 2 }, ...created]), "hybrid");
  // A history too short to show a policy change: assume the conversion is over.
  assert.equal(conversionPhase(true, [{ kind: "transfer", nonce: 7 }]), "hybrid");
});

import { runConversion } from "../src/index.ts";

// Count (4) + one Ed25519 record (99) + one hybrid record (5,360): what follows the unsigned bytes.
const SIGNATURE_LIST = 4 + 99 + 5_360;

/** A tiny fake chain. Each poll of the account is "a block later": what was broadcast is included. */
function fakeChain(spendable: number) {
  const state = { nonce: 0, multisig: false, sent: [] as { kind: string; nonce: number }[], pool: [] as string[], clock: 0 };
  const io = {
    account: async () => {
      for (const kind of state.pool.splice(0)) {
        state.sent.push({ kind, nonce: state.nonce });
        state.nonce += 1;
        state.multisig = true;
      }
      return { nonce: state.nonce, spendable, multisig: state.multisig };
    },
    history: async () => state.sent,
    // The fake node echoes the id of the transaction it received, as the real one does.
    broadcast: async (raw: string) => {
      const bytes = Uint8Array.from(raw.match(/../g)!, (h) => parseInt(h, 16));
      state.pool.push(bytes[4 + 21 + 8 + 8] === 1 ? "multisig_create" : "multisig_update");
      return { id: toHex(taggedHash("swanomaly/v1/tx", bytes.subarray(0, bytes.length - SIGNATURE_LIST))) };
    },
    wait: async (ms: number) => void (state.clock += ms),
    now: () => state.clock,
  };
  return { state, io };
}

const params = (chain: ReturnType<typeof fakeChain>, extra: { pending?: { n: number }; statuses?: string[] } = {}) => ({
  chainId: CHAIN_ID.devnet,
  own: keyPairOf(seed(7)),
  hybrid: hybridKeyPairOf(seed(7)),
  io: chain.io,
  pendingNonce: () => extra.pending?.n ?? 0,
  setPendingNonce: (n: number) => void (extra.pending && (extra.pending.n = n)),
  onStatus: (s: string) => void extra.statuses?.push(s),
});

test("runConversion sends the two steps in order, waiting for a block between them", async () => {
  const chain = fakeChain(10_000_000);
  const pending = { n: 0 };
  const statuses: string[] = [];
  await runConversion(params(chain, { pending, statuses }));
  assert.deepEqual(chain.state.sent, [
    { kind: "multisig_create", nonce: 0 },
    { kind: "multisig_update", nonce: 1 },
  ]);
  assert.equal(pending.n, 2);
  assert.equal(statuses.at(-1), "Done: your account is protected by a hybrid key.");
  assert.equal(conversionPhase(true, chain.state.sent), "hybrid");
});

test("runConversion refuses without the balance for the fees, and does nothing when already converted", async () => {
  const poor = fakeChain(1_000);
  await assert.rejects(runConversion(params(poor)), /not enough spendable/);
  assert.equal(poor.state.pool.length, 0, "nothing was sent");
  const done = fakeChain(10_000_000);
  done.state.multisig = true;
  done.state.nonce = 2;
  done.state.sent.push({ kind: "multisig_create", nonce: 0 }, { kind: "multisig_update", nonce: 1 });
  await runConversion(params(done));
  assert.equal(done.state.pool.length, 0, "nothing was sent");
});

test("runConversion resumes after step 1: only the update is sent", async () => {
  const half = fakeChain(10_000_000);
  half.state.multisig = true;
  half.state.nonce = 1;
  half.state.sent.push({ kind: "multisig_create", nonce: 0 });
  await runConversion(params(half));
  assert.deepEqual(half.state.sent.map((t) => t.kind), ["multisig_create", "multisig_update"]);
});

test("runConversion gives up when no block includes the transaction", async () => {
  const stuck = fakeChain(10_000_000);
  stuck.io.account = async () => ({ nonce: 0, spendable: 10_000_000, multisig: false });
  await assert.rejects(runConversion({ ...params(stuck), timeoutSeconds: 10 }), /no block included/);
});
