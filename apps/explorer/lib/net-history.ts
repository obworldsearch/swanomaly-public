// The distinct addresses the chain has shown, and how that number grew: the reader of /v1/network/history and the pure
// functions that turn its series into the living field (one point per address, or per group of addresses when there are
// too many to draw), the role legend and the sentences under the figure. Nothing here estimates: every figure is a count the
// API computed from the indexed chain; the field only decides where a point is drawn.
import type { AddressRoles, NetworkHistory } from "@swanomaly/sdk";

export type { AddressRoles, NetworkHistory };

/** The four roles an address is seen in, in the order the API breaks a tie (inside one block). */
export const ROLE_KEYS = ["miners", "share_holders", "senders", "recipients"] as const;
export type RoleKey = (typeof ROLE_KEYS)[number];

export const ROLE_TEXT: Record<RoleKey, { label: string; first: string; what: string }> = {
  miners: { label: "Block winners", first: "as a block winner", what: "named in a block header as its winner" },
  share_holders: { label: "Share holders", first: "as a paid share holder", what: "held a share paid by a block" },
  senders: { label: "Senders", first: "as a sender", what: "sent a transaction" },
  recipients: { label: "Recipients", first: "as a recipient", what: "named as the recipient of a transaction" },
};

export interface BucketLike {
  total: number;
  new: number;
  born: AddressRoles;
}

export interface FieldPlan {
  /** Addresses the plan stands for. */
  total: number;
  /** Addresses behind one point (1 until there are more than `cap`). */
  per: number;
  /** Points to draw. */
  count: number;
  /** For each point, the role the address was first seen in (an index into ROLE_KEYS). */
  role: Uint8Array;
  /** For each point, the bucket (index into the series) that revealed it. */
  bucket: Uint16Array;
}

/**
 * One point per address while there are at most `cap`; beyond that one point per `per` addresses, so a very large chain stays
 * readable and cheap to draw. The point of ordinal j stands for the address of ordinal j * per in order of first sight. The
 * bucket of a point and its first role come from the series' own counts (inside a bucket the API gives counts by role, not
 * which address is which, so roles are laid out in the order miner, share holder, sender, recipient).
 */
export function fieldPlan(series: readonly BucketLike[], cap: number): FieldPlan {
  const total = series.length === 0 ? 0 : series[series.length - 1]!.total;
  const per = Math.max(1, Math.ceil(total / Math.max(1, cap)));
  const count = Math.ceil(total / per);
  const role = new Uint8Array(count);
  const bucket = new Uint16Array(count);
  let b = 0;
  for (let j = 0; j < count; j++) {
    const ordinal = j * per;
    while (b < series.length - 1 && ordinal >= series[b]!.total) b++;
    const s = series[b]!;
    const offset = ordinal - (s.total - s.new);
    let edge = 0;
    let r = 0;
    for (; r < ROLE_KEYS.length - 1; r++) {
      edge += s.born[ROLE_KEYS[r]!];
      if (offset < edge) break;
    }
    role[j] = r;
    bucket[j] = b;
  }
  return { total, per, count, role, bucket };
}

/** How many points of the plan the first `through + 1` buckets reveal. */
export function pointsThrough(plan: FieldPlan, through: number): number {
  let lo = 0;
  let hi = plan.count;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (plan.bucket[mid]! <= through) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

const GOLDEN_ANGLE = 2.399963229728653;

/** The point of ordinal j of n on a sunflower spiral inside the unit disc: even spacing at any n, newest on the rim. */
export function sunflower(j: number, n: number): [number, number] {
  const r = Math.sqrt((j + 0.5) / Math.max(1, n));
  const a = j * GOLDEN_ANGLE;
  return [r * Math.cos(a), r * Math.sin(a)];
}

/** Distance between neighbours of a sunflower of n points on a disc of radius R (same unit as R). */
export function spacing(n: number, radius: number): number {
  return radius * Math.sqrt(Math.PI / Math.max(1, n));
}

/** Dot radius for n points on a disc of radius R: round and generous when there are few, a speck when there are many. */
export function dotRadius(n: number, radius: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, spacing(n, radius) * 0.36));
}

/** Addresses first seen in each role through a bucket (they add up to the total through it). */
export function bornThrough(series: readonly BucketLike[], through: number): AddressRoles {
  const out: AddressRoles = { miners: 0, share_holders: 0, senders: 0, recipients: 0 };
  for (let i = 0; i <= Math.min(through, series.length - 1); i++) for (const k of ROLE_KEYS) out[k] += series[i]!.born[k];
  return out;
}

/** The blocks a bucket spans, "blocks 120 to 239" or "block 4" (heights; `per` blocks to a bucket, the last may be shorter). */
export function bucketBlocks(index: number, series: readonly { height: number }[]): { from: number; to: number } {
  const to = series[index]?.height ?? 0;
  const from = index === 0 ? 0 : (series[index - 1]?.height ?? -1) + 1;
  return { from, to };
}

/** "block 7" or "blocks 120 to 239". */
export function blocksText(range: { from: number; to: number }): string {
  const f = (n: number) => n.toLocaleString("en-US");
  return range.from === range.to ? `block ${f(range.to)}` : `blocks ${f(range.from)} to ${f(range.to)}`;
}

/** Sentence for the share of the total a role holds ("43 % of all"), with one decimal and never above 100. */
export function ofTotal(part: number, total: number): string {
  if (total <= 0) return "";
  const tenths = Math.min(1000, Math.round((part * 1000) / total));
  return `${Math.floor(tenths / 10)}.${tenths % 10} %`;
}
