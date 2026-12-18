// Transactions (§6.13, B.4), Borsh-encoded exactly as the node does, so the id, the signature and the
// minimum fee match. Transfer.
import { taggedHash } from "./address.ts";
import { Writer } from "./writer.ts";
import { ML_DSA_65_PUBLIC_KEY_LEN, ML_DSA_65_SIGNATURE_LEN, type HybridKeyPair, signHybrid } from "./hybrid.ts";
import { type KeyPair, sign } from "./keys.ts";

/** Fee rule (§6.14): serialised size × 10 cygnets per byte. */
export const BASE_FEE_PER_BYTE = 10n;
export const MEMO_MAX = 128;

export interface Transfer {
  chainId: number;
  /** Sender address bytes (21). */
  sender: Uint8Array;
  nonce: bigint;
  fee: bigint;
  /** Recipient address bytes (21). */
  to: Uint8Array;
  /** Amount in cygnets. */
  amount: bigint;
  memo: Uint8Array;
}

function writeTransfer(w: Writer, t: Transfer) {
  if (t.sender.length !== 21 || t.to.length !== 21) throw new Error("addresses are 21 bytes");
  if (t.memo.length > MEMO_MAX) throw new Error(`a memo holds at most ${MEMO_MAX} bytes`);
  w.u32(t.chainId);
  w.fixed(t.sender);
  w.u64(t.nonce);
  w.u64(t.fee);
  w.u8(0); // TxKind::Transfer
  w.fixed(t.to);
  w.u64(t.amount);
  w.vec(t.memo);
}

/** Borsh bytes of the unsigned transaction. */
export function encodeTransfer(t: Transfer): Uint8Array {
  const w = new Writer();
  writeTransfer(w, t);
  return w.bytes();
}

/** The transaction id: H("swanomaly/v1/tx", borsh(tx)). */
export function transactionId(t: Transfer): Uint8Array {
  return taggedHash("swanomaly/v1/tx", encodeTransfer(t));
}

/** An Ed25519 key pair or a hybrid Ed25519 + ML-DSA-65 key pair (ADR 0134). */
export type Signer = KeyPair | HybridKeyPair;

export const isHybrid = (key: Signer): key is HybridKeyPair => "mlDsa" in key;

/** Signature scheme of a signer, for the fee estimate. */
export type Scheme = "ed25519" | "hybrid";

/** One signature record: key index, tagged key, tagged signature (B.4, ADR 0134). */
export function writeSignatureRecord(w: Writer, id: Uint8Array, keyIndex: number, key: Signer, deterministic: boolean) {
  w.u8(keyIndex);
  if (isHybrid(key)) {
    const signature = signHybrid(key, id, { deterministic });
    w.u8(1); // AuthKey::Hybrid (ADR 0134)
    w.fixed(key.ed25519.publicKey);
    w.fixed(key.mlDsa.publicKey);
    w.u8(1); // AuthSig::Hybrid
    w.fixed(signature.ed25519);
    w.fixed(signature.mlDsa);
  } else {
    w.u8(0); // AuthKey::Ed25519
    w.fixed(key.publicKey);
    w.u8(0); // AuthSig::Ed25519
    w.fixed(sign(key, id));
  }
}

/** The signature list of a single signer at key index 0. */
function writeSingleSignature(w: Writer, id: Uint8Array, key: Signer, deterministic: boolean) {
  w.u32(1);
  writeSignatureRecord(w, id, 0, key, deterministic);
}

/** Length of one signature record of a signer: key index (1) + tagged key + tagged signature. */
export function signatureRecordLength(scheme: Scheme): number {
  return scheme === "hybrid" ? 1 + (1 + 32 + ML_DSA_65_PUBLIC_KEY_LEN) + (1 + 64 + ML_DSA_65_SIGNATURE_LEN) : 1 + (1 + 32) + (1 + 64);
}

/** Length of the signature list of one signer: count (4) + key index (1) + tagged key + tagged signature. */
export function signatureListLength(scheme: Scheme): number {
  return 4 + signatureRecordLength(scheme);
}

/** Borsh bytes of the transaction signed by one key (key index 0). `deterministic` is for golden vectors only. */
export function signTransfer(t: Transfer, key: Signer, options: { deterministic?: boolean } = {}): Uint8Array {
  const w = new Writer();
  writeTransfer(w, t);
  writeSingleSignature(w, transactionId(t), key, options.deterministic ?? false);
  return w.bytes();
}

/** The minimum fee of a single-key transfer (the fee field has a fixed width). */
export function minimumFee(t: Omit<Transfer, "fee">, scheme: Scheme = "ed25519"): bigint {
  const signedLength = encodeTransfer({ ...t, fee: 0n }).length + signatureListLength(scheme);
  return BigInt(signedLength) * BASE_FEE_PER_BYTE;
}

export const toHex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
