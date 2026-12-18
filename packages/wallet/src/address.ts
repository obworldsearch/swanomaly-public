// Addresses (§6.3): version byte 0x00 and the first 20 bytes of the tagged hash
// H("swanomaly/v1/address", public key), in Bech32m with the network's prefix. A hybrid key (ADR 0134)
// has version 0x01 and its own tag.
import { blake3 } from "@noble/hashes/blake3.js";
import { bech32m } from "@scure/base";

export type Network = "mainnet" | "testnet" | "devnet";

export const HRP: Readonly<Record<Network, string>> = { mainnet: "swnm", testnet: "tswnm", devnet: "dswnm" };
export const CHAIN_ID: Readonly<Record<Network, number>> = { mainnet: 1, testnet: 2, devnet: 3 };

const ADDRESS_VERSION = 0x00;
/** Version byte of the address of a hybrid Ed25519 + ML-DSA-65 key (ADR 0134). */
export const ADDRESS_VERSION_HYBRID = 0x01;
export const ADDRESS_LEN = 21;

/** The protocol's tagged hash: BLAKE3 in key-derivation mode with the tag as context. */
export function taggedHash(tag: string, data: Uint8Array): Uint8Array {
  return blake3(data, { context: new TextEncoder().encode(tag) });
}

/** The 21 address bytes of an Ed25519 public key. */
export function addressBytes(publicKey: Uint8Array): Uint8Array {
  const out = new Uint8Array(ADDRESS_LEN);
  out[0] = ADDRESS_VERSION;
  out.set(taggedHash("swanomaly/v1/address", publicKey).subarray(0, ADDRESS_LEN - 1), 1);
  return out;
}

/** The 21 address bytes of a hybrid key: version 0x01 and H("swanomaly/v1/address-hybrid", ed25519 key || ML-DSA-65 key). */
export function hybridAddressBytes(ed25519Key: Uint8Array, mlDsaKey: Uint8Array): Uint8Array {
  const source = new Uint8Array(ed25519Key.length + mlDsaKey.length);
  source.set(ed25519Key, 0);
  source.set(mlDsaKey, ed25519Key.length);
  const out = new Uint8Array(ADDRESS_LEN);
  out[0] = ADDRESS_VERSION_HYBRID;
  out.set(taggedHash("swanomaly/v1/address-hybrid", source).subarray(0, ADDRESS_LEN - 1), 1);
  return out;
}

/** Bech32m text of address bytes on a network. */
export function encodeAddress(bytes: Uint8Array, network: Network): string {
  return bech32m.encode(HRP[network], bech32m.toWords(bytes), 90);
}

/** Decodes and checks an address (checksum, network prefix, length and version). */
export function decodeAddress(text: string, network: Network): Uint8Array {
  const t = text.trim();
  let parsed: { prefix: string; words: number[] };
  try {
    parsed = bech32m.decode(t as `${string}1${string}`, 90);
  } catch {
    throw new Error("not a valid address (checksum)");
  }
  if (parsed.prefix !== HRP[network]) throw new Error(`not a ${network} address`);
  const bytes = bech32m.fromWords(parsed.words);
  if (bytes.length !== ADDRESS_LEN || (bytes[0] !== ADDRESS_VERSION && bytes[0] !== ADDRESS_VERSION_HYBRID)) throw new Error("not a valid address (payload)");
  return bytes;
}

/** The address of a public key on a network. */
export function addressOf(publicKey: Uint8Array, network: Network): string {
  return encodeAddress(addressBytes(publicKey), network);
}
