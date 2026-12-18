// Middle truncation of hashes and addresses (premium direction, section 3: first 8, last 6).

export const HASH_HEAD = 8;
export const HASH_TAIL = 6;
export const ELLIPSIS = "\u2026";

export interface HashParts {
  /** First characters; the whole value when it is not truncated. */
  head: string;
  /** Last characters; empty when the value is not truncated. */
  tail: string;
  truncated: boolean;
}

/** Splits a value for display. A value that would not get shorter is kept whole, so the ellipsis
 * never replaces a single character. */
export function hashParts(value: string, head: number = HASH_HEAD, tail: number = HASH_TAIL): HashParts {
  if (!Number.isInteger(head) || !Number.isInteger(tail) || head < 0 || tail < 0) {
    throw new RangeError("head and tail must be non-negative integers");
  }
  if (value.length <= head + tail + ELLIPSIS.length) return { head: value, tail: "", truncated: false };
  return { head: value.slice(0, head), tail: value.slice(value.length - tail), truncated: true };
}

/** `0x1a2b3c…9f8e7d` style text: first 8, an ellipsis, last 6. */
export function truncateMiddle(value: string, head: number = HASH_HEAD, tail: number = HASH_TAIL): string {
  const p = hashParts(value, head, tail);
  return p.truncated ? `${p.head}${ELLIPSIS}${p.tail}` : p.head;
}
