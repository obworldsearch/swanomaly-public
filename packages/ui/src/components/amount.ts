// Fixed-decimal display of SWNM amounts. Input is an integer count of cygnets (1 SWNM = 10^8
// cygnets), so no floating point is involved anywhere.

export const CYGNETS_PER_SWNM = 100_000_000n;
export const MAX_DECIMALS = 8;
export const MINUS = "\u2212";

export type Rounding = "down" | "nearest";
export type SignDisplay = "auto" | "always";

export interface AmountParts {
  negative: boolean;
  /** Grouped integer part, for example "1,234". */
  whole: string;
  /** Exactly `decimals` digits; empty when `decimals` is 0. */
  fraction: string;
}

function toCygnets(value: bigint | number | string): bigint {
  if (typeof value === "bigint") return value;
  if (typeof value === "number") {
    if (!Number.isSafeInteger(value)) throw new RangeError("an amount in cygnets must be a safe integer");
    return BigInt(value);
  }
  if (!/^-?\d+$/.test(value)) throw new RangeError("an amount in cygnets must be an integer string");
  return BigInt(value);
}

/** Groups digits by thousands with a comma ("en-US"), without any locale dependency. */
export function group(digits: string): string {
  return digits.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}

/** Splits an amount into sign, grouped whole part and a fraction of exactly `decimals` digits.
 * With fewer than 8 decimals the default rounds toward zero, so a balance is never shown larger
 * than it is; `"nearest"` rounds half away from zero. */
export function amountParts(
  value: bigint | number | string,
  decimals: number = MAX_DECIMALS,
  rounding: Rounding = "down",
): AmountParts {
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > MAX_DECIMALS) {
    throw new RangeError(`decimals must be an integer from 0 to ${MAX_DECIMALS}`);
  }
  const cygnets = toCygnets(value);
  const negative = cygnets < 0n;
  const magnitude = negative ? -cygnets : cygnets;
  const step = 10n ** BigInt(MAX_DECIMALS - decimals);
  let units = magnitude / step;
  if (rounding === "nearest" && (magnitude % step) * 2n >= step) units += 1n;
  const scale = 10n ** BigInt(decimals);
  const whole = units / scale;
  const fraction = decimals === 0 ? "" : (units % scale).toString().padStart(decimals, "0");
  return { negative: negative && units !== 0n, whole: group(whole.toString()), fraction };
}

export interface FormatAmountOptions {
  decimals?: number;
  rounding?: Rounding;
  /** "always" adds "+" to positive amounts (a transaction delta); zero never has a sign. */
  signDisplay?: SignDisplay;
  /** Unit suffix; `false` for the bare number. */
  unit?: string | false;
}

/** "1,234.50000000 SWNM". Negative amounts use the true minus sign. */
export function formatAmount(value: bigint | number | string, options: FormatAmountOptions = {}): string {
  const { decimals = MAX_DECIMALS, rounding = "down", signDisplay = "auto", unit = "SWNM" } = options;
  const p = amountParts(value, decimals, rounding);
  const zero = !p.negative && p.whole === "0" && /^0*$/.test(p.fraction);
  const sign = p.negative ? MINUS : signDisplay === "always" && !zero ? "+" : "";
  const number = `${sign}${p.whole}${p.fraction ? `.${p.fraction}` : ""}`;
  return unit === false ? number : `${number} ${unit}`;
}
