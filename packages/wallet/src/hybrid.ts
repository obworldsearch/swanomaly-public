// Hybrid keys (ADR 0134): an Ed25519 key and an ML-DSA-65 key (FIPS 204) side by side. A transaction
// from a hybrid account carries two signatures over the same transaction id and BOTH must verify.
//
// The ML-DSA seed is derived from the Ed25519 seed of the same account node (decision D5), so one
// recovery phrase gives both keys: seed = BLAKE3 derive_key("swanomaly/v1/wallet/ml-dsa-65", ed25519 seed).
//
// Known limit: JavaScript signing is not constant-time (the library says so); verification handles
// public data only. The desktop wallet signs in Rust.
import { ml_dsa65 } from "@noble/post-quantum/ml-dsa.js";

import { taggedHash } from "./address.ts";
import { type KeyPair, keyPairOf, sign, verify } from "./keys.ts";

export const ML_DSA_65_PUBLIC_KEY_LEN = 1952;
export const ML_DSA_65_SIGNATURE_LEN = 3309;
/** Signature context of the ML-DSA half of a transaction signature. */
export const TX_ML_DSA_65_CONTEXT = new TextEncoder().encode("swanomaly/v1/tx-ml-dsa-65");
const WALLET_ML_DSA_SEED_CONTEXT = "swanomaly/v1/wallet/ml-dsa-65";

/** An ML-DSA-65 key pair. */
export interface MlDsaKeyPair {
  secretKey: Uint8Array;
  publicKey: Uint8Array;
}

/** A hybrid account key pair. */
export interface HybridKeyPair {
  ed25519: KeyPair;
  mlDsa: MlDsaKeyPair;
}

/** The public half of a hybrid key, as it appears in a signature record and in a policy. */
export interface HybridPublicKey {
  ed25519: Uint8Array;
  mlDsa: Uint8Array;
}

/** A hybrid signature: both halves. */
export interface HybridSignature {
  ed25519: Uint8Array;
  mlDsa: Uint8Array;
}

/** The hybrid key pair of an account from its Ed25519 secret (the SLIP-0010 node key). */
export function hybridKeyPairOf(ed25519Secret: Uint8Array): HybridKeyPair {
  const mlSeed = taggedHash(WALLET_ML_DSA_SEED_CONTEXT, ed25519Secret);
  const { secretKey, publicKey } = ml_dsa65.keygen(mlSeed);
  mlSeed.fill(0);
  return { ed25519: keyPairOf(ed25519Secret), mlDsa: { secretKey, publicKey } };
}

// One hybrid pair per unlocked session, keyed by the session's Ed25519 secret array, so that every
// screen shares one copy of the 4,032-byte ML-DSA secret key and `wipeKeys` can find it on lock.
const sessionHybrid = new WeakMap<Uint8Array, HybridKeyPair>();

/** The hybrid pair of an unlocked session (derived once, then reused until `wipeKeys`). */
export function hybridKeyPairFor(key: KeyPair): HybridKeyPair {
  let pair = sessionHybrid.get(key.secret);
  if (!pair) {
    pair = hybridKeyPairOf(key.secret);
    sessionHybrid.set(key.secret, pair);
  }
  return pair;
}

/**
 * Zeroes the secrets of a session when the wallet locks: the Ed25519 secret and, if one was derived,
 * the ML-DSA-65 secret key. JavaScript gives no stronger guarantee (the engine may have copied a
 * buffer, and the garbage collector decides when memory is reused); this removes the copies this
 * code holds.
 */
export function wipeKeys(key: KeyPair): void {
  const pair = sessionHybrid.get(key.secret);
  if (pair) {
    pair.mlDsa.secretKey.fill(0);
    sessionHybrid.delete(key.secret);
  }
  key.secret.fill(0);
}

export function hybridPublicKey(key: HybridKeyPair): HybridPublicKey {
  return { ed25519: key.ed25519.publicKey, mlDsa: key.mlDsa.publicKey };
}

/**
 * Signs `message` (the transaction id) with both keys. The ML-DSA half is hedged with fresh random
 * input unless `deterministic` is set (golden vectors and tests only).
 */
export function signHybrid(key: HybridKeyPair, message: Uint8Array, options: { deterministic?: boolean } = {}): HybridSignature {
  const mlDsa = options.deterministic
    ? ml_dsa65.sign(message, key.mlDsa.secretKey, { context: TX_ML_DSA_65_CONTEXT, extraEntropy: false })
    : ml_dsa65.sign(message, key.mlDsa.secretKey, { context: TX_ML_DSA_65_CONTEXT });
  return { ed25519: sign(key.ed25519, message), mlDsa };
}

/** Both halves must verify; neither alone is enough. */
export function verifyHybrid(publicKey: HybridPublicKey, message: Uint8Array, signature: HybridSignature): boolean {
  if (publicKey.mlDsa.length !== ML_DSA_65_PUBLIC_KEY_LEN || signature.mlDsa.length !== ML_DSA_65_SIGNATURE_LEN) return false;
  if (signature.ed25519.length !== 64 || publicKey.ed25519.length !== 32) return false;
  const edOk = verify(publicKey.ed25519, message, signature.ed25519);
  const mlOk = ml_dsa65.verify(signature.mlDsa, message, publicKey.mlDsa, { context: TX_ML_DSA_65_CONTEXT });
  return edOk && mlOk;
}
