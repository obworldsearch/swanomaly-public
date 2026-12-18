// The running totals behind the network contribution charts.
import type { Contribution } from "@swanomaly/sdk";

const DAY = 86_400;
/** Most points a chart draws (about eleven years of days). */
const MOST = 4_000;

export type CountKey = "shares_archived" | "share_batches_used" | "candidates" | "confirmed";

/**
 * The running total of one count, one point per UTC day from the first day with a count to the day
 * of the export. A day without a count keeps the total: the line is flat, not missing.
 */
export function running(c: Pick<Contribution, "days" | "as_of">, key: CountKey): { x: number; y: number }[] {
  const first = c.days[0]?.day;
  if (first === undefined) return [];
  const added = new Map(c.days.map((d) => [d.day, d[key]]));
  const lastCounted = c.days[c.days.length - 1]!.day;
  const exported = c.as_of === null || c.as_of === undefined ? lastCounted : c.as_of - (c.as_of % DAY);
  const last = Math.min(Math.max(lastCounted, exported), first + (MOST - 1) * DAY);
  const out: { x: number; y: number }[] = [];
  let total = 0;
  for (let day = first; day <= last; day += DAY) {
    total += added.get(day) ?? 0;
    out.push({ x: day, y: total });
  }
  return out;
}

/** A day as 2026-11-28. */
export const day = (unix: number) => new Date(unix * 1000).toISOString().slice(0, 10);
