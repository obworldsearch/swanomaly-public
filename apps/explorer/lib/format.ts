// Search classification of the explorer; the shared formatting lives in @swanomaly/ui.
export { swnm, ago, oneIn, short, utc } from "@swanomaly/ui";

/** What a search query names (§17.2: height, hash, address, transaction id or table code). */
export type Query =
  | { kind: "height"; value: number }
  | { kind: "hash"; value: string }
  | { kind: "address"; value: string }
  | { kind: "table"; value: string }
  | { kind: "unknown" };

export function classify(raw: string): Query {
  const q = raw.trim();
  if (/^\d{1,15}$/.test(q)) return { kind: "height", value: Number(q) };
  if (/^[0-9a-fA-F]{64}$/.test(q)) return { kind: "hash", value: q.toLowerCase() };
  if (/^[a-z]{2,8}1[0-9a-z]{20,}$/.test(q)) return { kind: "address", value: q };
  if (/^[A-Za-z]{3}-?\d{1,3}$/.test(q)) {
    const m = /^([A-Za-z]{3})-?(\d{1,3})$/.exec(q);
    return { kind: "table", value: `${m?.[1]?.toUpperCase()}-${m?.[2]?.padStart(2, "0")}` };
  }
  return { kind: "unknown" };
}

/** The part of an account the protection line reads (the public API's `Account`). */
export interface Protected {
  /** The address text: a version 0x01 address with no policy is a hybrid account from the start. */
  address?: string;
  multisig: boolean;
  policy?: { needed: number; keys: { scheme: "ed25519" | "hybrid" }[] };
}

const BECH32_CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";

/** The version byte of an address text (the first eight bits of its data part), or null when it does not parse. */
export function addressVersion(address: string): number | null {
  const at = address.lastIndexOf("1");
  if (at < 0) return null;
  const first = BECH32_CHARSET.indexOf(address[at + 1] ?? "");
  const second = BECH32_CHARSET.indexOf(address[at + 2] ?? "");
  return first < 0 || second < 0 ? null : (first << 3) | (second >> 2);
}

/** One line on how an account is protected (ADR 0134): a plain key, a hybrid key, or a multisig. */
export function protection(account: Protected): string {
  const p = account.policy;
  if (!account.multisig && account.address && addressVersion(account.address) === 1) {
    return "Hybrid address: Ed25519 and ML-DSA-65, both signatures needed (quantum-resistant)";
  }
  if (!account.multisig || !p) return account.multisig ? "Multisig account" : "Single Ed25519 key";
  const hybrid = p.keys.filter((k) => k.scheme === "hybrid").length;
  if (p.keys.length === 1 && p.needed === 1 && hybrid === 1) {
    return "Hybrid key: Ed25519 and ML-DSA-65, both signatures needed (quantum-resistant)";
  }
  const of = `Multisig: ${p.needed} of ${p.keys.length} keys`;
  return hybrid === 0 ? of : `${of}, ${hybrid} hybrid`;
}

/** The short label of an account's protection: shown as a badge next to the long line of `protection`. */
export type ProtectionKind = "hybrid" | "classical" | "multisig";

export function protectionKind(account: Protected): ProtectionKind {
  const p = account.policy;
  if (!account.multisig && account.address && addressVersion(account.address) === 1) return "hybrid";
  if (!account.multisig) return "classical";
  if (p && p.keys.length === 1 && p.needed === 1 && p.keys[0]?.scheme === "hybrid") return "hybrid";
  return "multisig";
}

/** Whole number with English grouping; anything that is not a finite number is unknown, never 0. */
export function figure(n: number | null | undefined): string {
  return n === null || n === undefined || !Number.isFinite(n) ? "Unknown" : Math.round(n).toLocaleString("en-US");
}
