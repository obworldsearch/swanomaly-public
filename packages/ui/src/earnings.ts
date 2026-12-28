// Earnings of one address, rebuilt from public chain data (§17.3 Earnings, §17.4): blocks it won,
// and the shares paid to it. Pure and exact (amounts stay integers of
// cygnets), shared by the desktop app, the mobile app and the web wallet. A miner sees his own
// rewards: 90% of every subsidy goes to miners (block winner and paid shares), 10% to the
// Development Fund (ADR 0140), and nothing else is paid by the protocol.

import { plainSwnm } from "./format.ts";

export type EarningKind = "block" | "share";

export interface EarningRow {
  /** Unix seconds of the paying block. */
  timestamp: number;
  height: number;
  kind: EarningKind;
  /** Cygnets. */
  amount: bigint;
  /** Block hash (block) or shares count (share). */
  reference: string;
}

export interface RewardsInput {
  blocks: ReadonlyArray<{ height: number; hash: string; timestamp: number; reward: number; /** Paid for the shares the block lists; an older API does not state it. */ listing_reward?: number }>;
  shares: ReadonlyArray<{ height: number; timestamp: number; shares: number; amount: number }>;
}

/** Every earning of the address whose rewards are given, newest first: blocks won and shares paid. */
export function earningRows(rewards: RewardsInput): EarningRow[] {
  const rows: EarningRow[] = [
    ...rewards.blocks.map((b) => ({ timestamp: b.timestamp, height: b.height, kind: "block" as const, amount: BigInt(b.reward) + BigInt(b.listing_reward ?? 0), reference: b.hash })),
    ...rewards.shares.map((s) => ({
      timestamp: s.timestamp,
      height: s.height,
      kind: "share" as const,
      amount: BigInt(s.amount),
      reference: `${s.shares} share${s.shares === 1 ? "" : "s"}`,
    })),
  ];
  return rows.sort((a, b) => b.height - a.height || a.kind.localeCompare(b.kind));
}

/** UTC calendar day (YYYY-MM-DD) of a unix timestamp. */
export function utcDay(unix: number): string {
  return new Date(unix * 1000).toISOString().slice(0, 10);
}

export interface DailyEarnings {
  day: string;
  block: bigint;
  share: bigint;
  total: bigint;
}

/** Totals per UTC day, oldest first, with every day between the first and the last (zeros). */
export function dailyTotals(rows: readonly EarningRow[]): DailyEarnings[] {
  const byDay = new Map<string, DailyEarnings>();
  for (const r of rows) {
    const day = utcDay(r.timestamp);
    const d = byDay.get(day) ?? { day, block: 0n, share: 0n, total: 0n };
    d[r.kind] += r.amount;
    d.total += r.amount;
    byDay.set(day, d);
  }
  const days = [...byDay.keys()].sort();
  if (days.length === 0) return [];
  const out: DailyEarnings[] = [];
  for (let t = Date.parse(`${days[0]}T00:00:00Z`); t <= Date.parse(`${days.at(-1)}T00:00:00Z`); t += 86_400_000) {
    const day = new Date(t).toISOString().slice(0, 10);
    out.push(byDay.get(day) ?? { day, block: 0n, share: 0n, total: 0n });
  }
  return out;
}

/** Sum of the rows' amounts. */
export function totalOf(rows: readonly EarningRow[]): bigint {
  return rows.reduce((a, r) => a + r.amount, 0n);
}

const KIND_LABEL: Record<EarningKind, string> = {
  block: "Block reward",
  share: "Share payout",
};

/** The label of an earning. */
export function earningLabel(r: EarningRow): string {
  return KIND_LABEL[r.kind];
}

function csvField(s: string): string {
  // Quote every text field; neutralise spreadsheet formulas (CSV injection).
  const safe = /^[=+\-@\t\r]/.test(s) ? `'${s}` : s;
  return `"${safe.replace(/"/g, '""')}"`;
}

/**
 * CSV for tax reporting (§17.3): one line per earning, oldest first, UTC dates, amounts in SWNM
 * (exact decimal) and in cygnets. RFC 4180 line endings.
 */
export function earningsCsv(rows: readonly EarningRow[], address: string): string {
  const header = ["date_utc", "time_utc", "block_height", "type", "amount_swnm", "amount_cygnets", "reference", "address"];
  const lines = [...rows]
    .sort((a, b) => a.height - b.height || a.kind.localeCompare(b.kind))
    .map((r) => {
      const iso = new Date(r.timestamp * 1000).toISOString();
      return [
        iso.slice(0, 10),
        iso.slice(11, 19),
        String(r.height),
        csvField(earningLabel(r)),
        plainSwnm(r.amount),
        r.amount.toString(),
        csvField(r.reference),
        csvField(address),
      ].join(",");
    });
  return [header.join(","), ...lines].join("\r\n") + "\r\n";
}
