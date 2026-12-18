// Multisig policy changes (B.4, ADR 0134): `MultisigCreate` and `MultisigUpdate`, and the two-step
// conversion of an Ed25519 account to a hybrid Ed25519 + ML-DSA-65 key WITHOUT changing its address:
//
//   1. MultisigCreate  2 of 2 over {the account's own Ed25519 key, the hybrid key}, signed by both;
//   2. MultisigUpdate  1 of 1 over {the hybrid key}, signed by both (authorised by the 2-of-2 policy).
//
// After step 2 the account keeps its version 0x00 address, only the hybrid key can spend, and an
// attacker who forges the old Ed25519 key alone cannot. Step 2 must wait until a block has included
// step 1 (the node refuses an update of an account that has no policy yet).
import { taggedHash } from "./address.ts";
import { type HybridKeyPair } from "./hybrid.ts";
import type { KeyPair } from "./keys.ts";
import { type Scheme, type Signer, BASE_FEE_PER_BYTE, isHybrid, signatureRecordLength, writeSignatureRecord } from "./transaction.ts";
import { Writer } from "./writer.ts";

/** A key of a policy: Ed25519 alone, or the two halves of a hybrid key. */
export type PolicyKey = { scheme: "ed25519"; ed25519: Uint8Array } | { scheme: "hybrid"; ed25519: Uint8Array; mlDsa: Uint8Array };

export interface Policy {
  threshold: number;
  keys: PolicyKey[];
  /** Key indexes that must always sign. */
  required: number[];
}

export interface PolicyChange {
  chainId: number;
  /** The account whose policy changes (21 address bytes). */
  sender: Uint8Array;
  nonce: bigint;
  fee: bigint;
  /** `create` converts a single-key account; `update` replaces the policy of a multisig account. */
  kind: "create" | "update";
  policy: Policy;
}

function writeKey(w: Writer, key: PolicyKey) {
  if (key.scheme === "ed25519") {
    w.u8(0);
    w.fixed(key.ed25519);
  } else {
    w.u8(1);
    w.fixed(key.ed25519);
    w.fixed(key.mlDsa);
  }
}

function writePolicyChange(w: Writer, t: PolicyChange) {
  if (t.sender.length !== 21) throw new Error("addresses are 21 bytes");
  w.u32(t.chainId);
  w.fixed(t.sender);
  w.u64(t.nonce);
  w.u64(t.fee);
  w.u8(t.kind === "create" ? 1 : 2); // TxKind::MultisigCreate = 1, MultisigUpdate = 2
  w.u8(t.policy.threshold);
  w.u32(t.policy.keys.length);
  for (const key of t.policy.keys) writeKey(w, key);
  w.vec(Uint8Array.from(t.policy.required));
}

/** Borsh bytes of the unsigned transaction. */
export function encodePolicyChange(t: PolicyChange): Uint8Array {
  const w = new Writer();
  writePolicyChange(w, t);
  return w.bytes();
}

/** The transaction id, which is the message every signer signs. */
export function policyChangeId(t: PolicyChange): Uint8Array {
  return taggedHash("swanomaly/v1/tx", encodePolicyChange(t));
}

/** A signer and the index of its key in the policy that authorises the transaction. */
export interface IndexedSigner {
  index: number;
  signer: Signer;
}

/** Borsh bytes of the transaction signed by `signers`, in strictly increasing index order. */
export function signPolicyChange(t: PolicyChange, signers: readonly IndexedSigner[], options: { deterministic?: boolean } = {}): Uint8Array {
  if (signers.length === 0 || signers.length > 16) throw new Error("between 1 and 16 signers");
  if (!signers.every((s, i) => i === 0 || s.index > signers[i - 1]!.index)) throw new Error("signer indexes must strictly increase");
  const w = new Writer();
  writePolicyChange(w, t);
  const id = policyChangeId(t);
  w.u32(signers.length);
  for (const s of signers) writeSignatureRecord(w, id, s.index, s.signer, options.deterministic ?? false);
  return w.bytes();
}

/** The minimum fee (§6.14): serialised size × 10 cygnets, the signatures included. */
export function minimumPolicyChangeFee(t: Omit<PolicyChange, "fee">, schemes: readonly Scheme[]): bigint {
  const signatures = schemes.reduce((n, s) => n + signatureRecordLength(s), 4);
  return BigInt(encodePolicyChange({ ...t, fee: 0n }).length + signatures) * BASE_FEE_PER_BYTE;
}

/** The public policy key of a signer. */
export function policyKeyOf(signer: Signer): PolicyKey {
  return isHybrid(signer)
    ? { scheme: "hybrid", ed25519: signer.ed25519.publicKey, mlDsa: signer.mlDsa.publicKey }
    : { scheme: "ed25519", ed25519: signer.publicKey };
}

/** The two policies of the conversion of an Ed25519 account to a hybrid key. */
export function conversionPolicies(own: KeyPair, hybrid: HybridKeyPair): { create: Policy; update: Policy } {
  const hybridKey = policyKeyOf(hybrid);
  return {
    create: { threshold: 2, keys: [policyKeyOf(own), hybridKey], required: [] },
    update: { threshold: 1, keys: [hybridKey], required: [] },
  };
}
