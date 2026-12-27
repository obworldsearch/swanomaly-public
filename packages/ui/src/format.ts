// Formatting shared by the public apps (pure, unit-tested).

const CYGNETS_PER_SWNM = 100_000_000n;

/** Cygnets as SWNM with up to 8 decimals, trailing zeros trimmed. */
export function swnm(cygnets: number | bigint): string {
  const s = BigInt(cygnets);
  const whole = s / CYGNETS_PER_SWNM;
  const frac = (s % CYGNETS_PER_SWNM).toString().padStart(8, "0").replace(/0+$/, "");
  return `${whole.toLocaleString("en-US")}${frac ? "." + frac : ""} SWNM`;
}

/** "1 in 2^k attempts" (§17.1): rarity is unitless bits. */
export function oneIn(bits: string): string {
  return `1 in 2^${bits} attempts`;
}

/** A rate in hashes per second with the usual prefixes: H/s, kH/s, MH/s, GH/s, TH/s, PH/s, EH/s.
 * One hash is one attempt (one simulator run plus the final hash condition, docs/HASHRATE.md). */
export function hashrate(perSecond: number): string {
  const units = ["H/s", "kH/s", "MH/s", "GH/s", "TH/s", "PH/s", "EH/s"];
  let value = Math.max(0, perSecond);
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${value.toLocaleString("en-US", { maximumFractionDigits: 2 })} ${units[unit]}`;
}

/** Time since a unix timestamp, in plain English. */
export function ago(unix: number, now: number = Date.now() / 1000): string {
  const d = Math.max(0, Math.floor(now - unix));
  if (d < 60) return `${d} s ago`;
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  return `${Math.floor(d / 86400)} d ago`;
}

/** First and last six characters, for long hashes and addresses (§17.9). */
export function short(s: string, keep = 6): string {
  return s.length <= keep * 2 + 1 ? s : `${s.slice(0, keep)}…${s.slice(-keep)}`;
}

/** UTC date and time of a unix timestamp. */
export function utc(unix: number): string {
  return new Date(unix * 1000).toISOString().replace("T", " ").replace(/\.\d+Z$/, " UTC");
}

/** Parses an amount typed in SWNM ("12.5", up to 8 decimals) into cygnets; `null` for anything
 * that is not a plain positive decimal. Exact: no floating point. */
export function parseSwnm(text: string): bigint | null {
  const t = text.trim().replace(/[\s_]/g, "");
  const m = /^(\d{1,9})(?:[.,](\d{1,8}))?$/.exec(t);
  if (!m) return null;
  const v = BigInt(m[1]!) * CYGNETS_PER_SWNM + BigInt((m[2] ?? "").padEnd(8, "0"));
  return v > 0n ? v : null;
}

/** Cygnets as a plain SWNM string (no grouping), for inputs. */
export function plainSwnm(cygnets: bigint): string {
  const frac = (cygnets % CYGNETS_PER_SWNM).toString().padStart(8, "0").replace(/0+$/, "");
  return `${cygnets / CYGNETS_PER_SWNM}${frac ? "." + frac : ""}`;
}

/**
 * The text of a public note: the API serves the memo's bytes as hex. Returns the decoded UTF-8 text, or `0x` and the hex
 * when the bytes are not plain readable text (control or direction-changing characters are never drawn), or null when empty.
 */
export function memoText(hex: string | null | undefined): string | null {
  if (!hex) return null;
  if (hex.length % 2 !== 0 || !/^[0-9a-fA-F]+$/.test(hex)) return hex;
  const bytes = Uint8Array.from({ length: hex.length / 2 }, (_, i) => parseInt(hex.slice(2 * i, 2 * i + 2), 16));
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    // Cc: control characters. Cf: invisible formatting, which includes the direction overrides.
    return /[\p{Cc}\p{Cf}]/u.test(text) ? `0x${hex}` : text;
  } catch {
    return `0x${hex}`;
  }
}
