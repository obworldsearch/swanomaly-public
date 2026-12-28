// The chain in a compact form: columns of numbers instead of a record per block, so that a page can hand thousands of blocks to
// the browser in a few kilobytes. Pure functions, shared by the server, the browser and the tests.
import type { ChainBlock } from "./chain.ts";

export interface ChainPack {
  /** Height of the first block of the columns; the others follow one by one. */
  from: number;
  /** Seconds after `t0`. */
  t0: number;
  t: number[];
  /** Table id. */
  id: number[];
  /** Paid shares. */
  s: number[];
  /** Transactions. */
  x: number[];
  /** Difficulty and rarity, in hundredths of a bit. */
  d: number[];
  r: number[];
  /** Index of the winner in `who`. */
  m: number[];
  who: string[];
}

export interface PackRow {
  height: number;
  timestamp: number;
  table_id: number;
  share_count: number;
  tx_count: number;
  difficulty: number;
  rarity: number;
  miner: string;
}

type Source = Pick<ChainBlock, "height" | "timestamp" | "table_id" | "share_count" | "tx_count" | "difficulty_bits" | "rarity_bits" | "miner">;

/** Packs consecutive blocks, given in any order. A gap in the heights ends the pack: the newest run is kept. */
export function pack(blocks: readonly Source[]): ChainPack {
  const sorted = [...blocks].sort((a, b) => a.height - b.height);
  let start = sorted.length - 1;
  while (start > 0 && sorted[start - 1]!.height === sorted[start]!.height - 1) start--;
  const run = sorted.slice(Math.max(0, start));
  const who: string[] = [];
  const at = new Map<string, number>();
  const index = (a: string) => {
    let i = at.get(a);
    if (i === undefined) {
      i = who.push(a) - 1;
      at.set(a, i);
    }
    return i;
  };
  const t0 = run[0]?.timestamp ?? 0;
  return {
    from: run[0]?.height ?? 0,
    t0,
    t: run.map((b) => b.timestamp - t0),
    id: run.map((b) => b.table_id),
    s: run.map((b) => b.share_count),
    x: run.map((b) => b.tx_count),
    d: run.map((b) => Math.round(Number(b.difficulty_bits) * 100)),
    r: run.map((b) => Math.round(Number(b.rarity_bits) * 100)),
    m: run.map((b) => index(b.miner)),
    who,
  };
}

export const size = (p: ChainPack): number => p.id.length;
export const tipOf = (p: ChainPack): number => p.from + p.id.length - 1;

export function row(p: ChainPack, i: number): PackRow {
  return { height: p.from + i, timestamp: p.t0 + p.t[i]!, table_id: p.id[i]!, share_count: p.s[i]!, tx_count: p.x[i]!, difficulty: p.d[i]! / 100, rarity: p.r[i]! / 100, miner: p.who[p.m[i]!]! };
}

/** The latest `n` blocks of a pack. */
export function tail(p: ChainPack, n: number): ChainPack {
  const k = Math.max(0, p.id.length - n);
  if (k === 0) return p;
  const cut = (a: number[]) => a.slice(k);
  return { from: p.from + k, t0: p.t0, t: cut(p.t), id: cut(p.id), s: cut(p.s), x: cut(p.x), d: cut(p.d), r: cut(p.r), m: cut(p.m), who: p.who };
}

/**
 * When each block was made, for "3 min ago": a miner's clock can run ahead of the blocks that follow, so a block is never shown
 * as newer than its successors.
 */
export function settled(p: ChainPack): number[] {
  const out = p.t.map((t) => p.t0 + t);
  for (let i = out.length - 2; i >= 0; i--) out[i] = Math.min(out[i]!, out[i + 1]!);
  return out;
}

/** Seconds between a block and the one below it (never negative). The genesis block is not mined, so block 1 has none. */
export function gaps(p: ChainPack): { height: number; seconds: number }[] {
  const out: { height: number; seconds: number }[] = [];
  for (let i = 1; i < p.t.length; i++) if (p.from + i > 1) out.push({ height: p.from + i, seconds: Math.max(0, p.t[i]! - p.t[i - 1]!) });
  return out;
}

export interface Pulse {
  /** Mean seconds between blocks over the latest `blocks`. */
  seconds: number | null;
  blocks: number;
  shares: number;
}

export function pulse(p: ChainPack, over = 60): Pulse {
  const last = p.t.length - 1;
  const first = Math.max(p.from === 0 ? 1 : 0, last - over);
  const blocks = Math.max(0, last - first);
  return { blocks, seconds: blocks > 0 ? (p.t[last]! - p.t[first]!) / blocks : null, shares: p.s.reduce((a, b) => a + b, 0) };
}

/** Blocks per table id, over the mined blocks of the pack. */
export function perTable(p: ChainPack): Map<number, number> {
  const out = new Map<number, number>();
  p.id.forEach((id, i) => {
    if (p.from + i > 0) out.set(id, (out.get(id) ?? 0) + 1);
  });
  return out;
}

export interface Winner {
  address: string;
  blocks: number;
  /** Blocks among the latest 500. */
  recent: number;
  latest: number;
}

export function winners(p: ChainPack): Winner[] {
  const by = new Map<number, Winner>();
  const n = p.m.length;
  p.m.forEach((m, i) => {
    const height = p.from + i;
    if (height === 0) return;
    const w = by.get(m) ?? { address: p.who[m]!, blocks: 0, recent: 0, latest: 0 };
    w.blocks += 1;
    if (i >= n - 500) w.recent += 1;
    w.latest = height;
    by.set(m, w);
  });
  return [...by.values()].sort((a, b) => b.blocks - a.blocks || b.latest - a.latest);
}

/** Adds the blocks that follow the pack (heard live in the browser). A hole or an older block changes nothing. */
export function grow(p: ChainPack, blocks: readonly Source[]): ChainPack {
  const next = [...blocks].sort((a, b) => a.height - b.height).filter((b) => b.height > tipOf(p));
  const run: Source[] = [];
  for (const b of next) {
    if (b.height !== tipOf(p) + run.length + 1) break;
    run.push(b);
  }
  if (run.length === 0) return p;
  const who = [...p.who];
  const m = run.map((b) => {
    const i = who.indexOf(b.miner);
    return i >= 0 ? i : who.push(b.miner) - 1;
  });
  return {
    from: p.from,
    t0: p.t0,
    t: [...p.t, ...run.map((b) => b.timestamp - p.t0)],
    id: [...p.id, ...run.map((b) => b.table_id)],
    s: [...p.s, ...run.map((b) => b.share_count)],
    x: [...p.x, ...run.map((b) => b.tx_count)],
    d: [...p.d, ...run.map((b) => Math.round(Number(b.difficulty_bits) * 100))],
    r: [...p.r, ...run.map((b) => Math.round(Number(b.rarity_bits) * 100))],
    m: [...p.m, ...m],
    who,
  };
}
