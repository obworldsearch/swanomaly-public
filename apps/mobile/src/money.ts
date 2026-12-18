// Amounts as the wallet shows them: whole SWNM large, the first decimals next to it, the rest quiet. Integer cygnets in
// (1 SWNM = 10^8), no floating point; rounding is always toward zero, so a balance is never shown larger than it is.
const CYGNETS = 100_000_000n;

export interface MoneyParts {
  negative: boolean;
  /** Grouped whole part, "1,234". */
  whole: string;
  /** The first `lead` decimals. */
  lead: string;
  /** The remaining decimals up to 8. */
  rest: string;
}

const group = (digits: string) => digits.replace(/\B(?=(\d{3})+(?!\d))/g, ",");

export function moneyParts(value: bigint | number, lead = 2): MoneyParts {
  const v = BigInt(value);
  const negative = v < 0n;
  const m = negative ? -v : v;
  const frac = (m % CYGNETS).toString().padStart(8, "0");
  return { negative: negative && m !== 0n, whole: group((m / CYGNETS).toString()), lead: frac.slice(0, lead), rest: frac.slice(lead) };
}

/** "12.50000000 SWNM" (all eight decimals), with a true minus sign; `signed` adds "+" to positive amounts. */
export function money(value: bigint | number, options: { signed?: boolean; unit?: boolean } = {}): string {
  const p = moneyParts(value, 8);
  const zero = !p.negative && p.whole === "0" && /^0*$/.test(p.lead);
  const sign = p.negative ? "\u2212" : options.signed && !zero ? "+" : "";
  return `${sign}${p.whole}.${p.lead}${options.unit === false ? "" : " SWNM"}`;
}

/** The text of a count-up frame: the integer in flight, formatted the same way as its final value. */
export const frame = (cygnets: number) => moneyParts(Math.max(0, Math.round(cygnets)));

/** A compact amount for a list row: trailing zeros dropped down to two decimals, "+11.00 SWNM", "−0.5 SWNM". */
export function moneyShort(value: bigint | number, options: { signed?: boolean } = {}): string {
  const p = moneyParts(value, 8);
  const zero = !p.negative && p.whole === "0" && /^0*$/.test(p.lead);
  const sign = p.negative ? "−" : options.signed && !zero ? "+" : "";
  const dec = p.lead.replace(/0+$/, "").padEnd(2, "0");
  return `${sign}${p.whole}.${dec} SWNM`;
}
