// Scale of the astrolabe dial (§17.3). Pure functions, so they can be tested without a browser.

/** Decades engraved on the dial at the least: 1 to 100,000 attempts per second. */
export const MIN_DECADES = 5;
/** Decades at the most: up to 10^12 attempts per second; above that the needle stays at the end. */
export const MAX_DECADES = 12;

/** The scale grows with the rate: 5 decades up to 100,000 /s, then one more decade each time the rate passes a power of ten. */
export function dialDecades(rate: number): number {
  if (!Number.isFinite(rate) || rate <= 1) return MIN_DECADES;
  return Math.min(MAX_DECADES, Math.max(MIN_DECADES, Math.ceil(Math.log10(rate))));
}

/** Needle angle in degrees, from -135 (1 /s) to +135 (10^decades /s), logarithmic. */
export function dialAngle(value: number, decades: number): number {
  const v = Number.isFinite(value) ? Math.max(1, value) : 1;
  return -135 + (Math.min(decades, Math.log10(v)) / decades) * 270;
}

const SUPERSCRIPT = "⁰¹²³⁴⁵⁶⁷⁸⁹";

/** Label of a decade: "1", "10", "10²", "10¹¹". */
export function decadeLabel(d: number): string {
  if (d === 0) return "1";
  if (d === 1) return "10";
  return `10${[...String(d)].map((c) => SUPERSCRIPT[Number(c)]).join("")}`;
}

/** Engraved decades that get a number: all of them up to 7 decades, then every other one so the numbers do not touch. */
export function labelledDecades(decades: number): number[] {
  const step = decades > 7 ? 2 : 1;
  return Array.from({ length: decades + 1 }, (_, d) => d).filter((d) => d % step === 0 || d === decades);
}

/** How many cards are drawn in the pile; the number beside it gives the real count. */
export const PILE_MAX = 5;
