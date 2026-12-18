// Earnings for the dashboard: SWNM from the public chain data. An amount that could not be read is `null` (shown as unknown),
// never 0; a day with nothing paid is a real 0.
import { earningRows, totalOf, utcDay, type EarningRow } from "@swanomaly/ui";

import type { EarningsData } from "./commands.ts";

/** Start of today (UTC) in unix seconds. */
export function startOfDay(nowSec: number): number {
  return Date.parse(`${utcDay(nowSec)}T00:00:00Z`) / 1000;
}

export function rowsOf(data: EarningsData | null): EarningRow[] | null {
  return data ? earningRows(data.rewards) : null;
}

/** Cygnets paid since `sinceSec`, or `null` while the data is unknown. */
export function paidSince(rows: readonly EarningRow[] | null, sinceSec: number): bigint | null {
  return rows === null ? null : totalOf(rows.filter((r) => r.timestamp >= sinceSec));
}

export interface EarningsSummary {
  today: bigint | null;
  week: bigint | null;
  total: bigint | null;
  /** Number of blocks this address won (`null` while unknown). */
  blocks: number | null;
}

export function summarise(data: EarningsData | null, nowSec: number): EarningsSummary {
  const rows = rowsOf(data);
  return {
    today: paidSince(rows, startOfDay(nowSec)),
    week: paidSince(rows, nowSec - 7 * 86_400),
    total: rows === null ? null : totalOf(rows),
    blocks: data ? data.rewards.blocks.length : null,
  };
}
