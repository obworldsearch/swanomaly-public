// Recovery phrase and keys (§17.3): 24 words from the BIP-39 English list; Ed25519 keys derived
// with SLIP-0010 on the fully hardened path m/44'/C'/0'/0'/i'.
//
// C is the SLIP-0044 coin type. Mainnet's is 1,000,000 (ADR 0159; the row in the SLIP-0044
// registry is still to be requested, nothing in the protocol depends on it); devnet and testnet
// use 1, the value SLIP-0044 reserves for "Testnet (all coins)".
import { ed25519 } from "@noble/curves/ed25519.js";
import { hmac } from "@noble/hashes/hmac.js";
import { sha512 } from "@noble/hashes/sha2.js";
import { generateMnemonic, mnemonicToSeedSync, validateMnemonic } from "@scure/bip39";
import { wordlist } from "@scure/bip39/wordlists/english.js";

import type { Network } from "./address.ts";

/** SLIP-0044 coin type per network (ADR 0159); `null` for a network with none. */
export const COIN_TYPE: Readonly<Record<Network, number | null>> = { mainnet: 1000000, testnet: 1, devnet: 1 };

const HARDENED = 0x8000_0000;

/** A new 24-word recovery phrase (256 bits of entropy from the platform CSPRNG). */
export function newRecoveryPhrase(): string {
  return generateMnemonic(wordlist, 256);
}

/** Whether a phrase is a valid 24-word BIP-39 English phrase (checksum included). */
export function isRecoveryPhrase(phrase: string): boolean {
  const words = normalise(phrase);
  return words.split(" ").length === 24 && validateMnemonic(words, wordlist);
}

function normalise(phrase: string): string {
  return phrase.trim().toLowerCase().split(/\s+/).join(" ");
}

/** The BIP-39 seed of a phrase (no passphrase). */
export function seedOf(phrase: string): Uint8Array {
  if (!isRecoveryPhrase(phrase)) throw new Error("not a valid 24-word recovery phrase");
  return mnemonicToSeedSync(normalise(phrase));
}

export interface Node {
  key: Uint8Array;
  chainCode: Uint8Array;
}

/** SLIP-0010 master node for Ed25519. */
export function masterNode(seed: Uint8Array): Node {
  const i = hmac(sha512, new TextEncoder().encode("ed25519 seed"), seed);
  return { key: i.slice(0, 32), chainCode: i.slice(32) };
}

/** SLIP-0010 hardened child (Ed25519 has hardened derivation only). */
export function childNode(parent: Node, index: number): Node {
  if (!Number.isInteger(index) || index < 0 || index >= HARDENED) throw new Error("index out of range");
  const data = new Uint8Array(37);
  data[0] = 0;
  data.set(parent.key, 1);
  new DataView(data.buffer).setUint32(33, (index | HARDENED) >>> 0, false);
  const i = hmac(sha512, parent.chainCode, data);
  return { key: i.slice(0, 32), chainCode: i.slice(32) };
}

/** Derives a node along hardened indexes (each given without the hardened bit). */
export function derive(seed: Uint8Array, path: readonly number[]): Node {
  return path.reduce(childNode, masterNode(seed));
}

/** The account path m/44'/C'/0'/0'/i' of a network. */
export function accountPath(network: Network, index: number): number[] {
  const coin = COIN_TYPE[network];
  if (coin === null) throw new Error("the mainnet SLIP-0044 coin type is not registered yet (D-13)");
  return [44, coin, 0, 0, index];
}

/** An Ed25519 key pair. */
export interface KeyPair {
  secret: Uint8Array;
  publicKey: Uint8Array;
}

export function keyPairOf(secret: Uint8Array): KeyPair {
  return { secret, publicKey: ed25519.getPublicKey(secret) };
}

/** The key pair of account `index` of a phrase on a network. */
export function accountKey(phrase: string, network: Network, index = 0): KeyPair {
  return keyPairOf(derive(seedOf(phrase), accountPath(network, index)).key);
}

/** Ed25519 signature (RFC 8032, deterministic). */
export function sign(key: KeyPair, message: Uint8Array): Uint8Array {
  return ed25519.sign(message, key.secret);
}

export function verify(publicKey: Uint8Array, message: Uint8Array, signature: Uint8Array): boolean {
  return ed25519.verify(signature, message, publicKey);
}
