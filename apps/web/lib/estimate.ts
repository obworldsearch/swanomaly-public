// What a machine could mine on average, from public figures only: its speed on each simulation, the difficulty of the latest blocks won
// on it, and the rules of the coin. A block of difficulty L takes 2^L runs on average, and the chain aims at one block per 120 seconds,
// so the part of the network a machine represents on a simulation is speed × 120 / 2^L.
import { ERA_LENGTH, INITIAL_SUBSIDY_SWNM, MINER_BPS, SLOW_START_BLOCKS, SLOW_START_INITIAL_BPS, TARGET_BLOCK_TIME } from "@swanomaly/ui";

export const BLOCKS_PER_DAY = 86_400 / TARGET_BLOCK_TIME;
/** Shares are 64 times easier than a block (2^6). */
export const SHARES_PER_BLOCK = 64;

/** New coins of a block, in SWNM: the slow start, then the halvings. The chain counts in whole cygnets; this is for an average only. */
export function subsidyAt(height: number): number {
  const full = INITIAL_SUBSIDY_SWNM / 2 ** Math.floor(height / ERA_LENGTH);
  if (height >= SLOW_START_BLOCKS) return full;
  const start = SLOW_START_INITIAL_BPS / 10_000;
  return full * (start + ((1 - start) * height) / SLOW_START_BLOCKS);
}

/** The middle value of the difficulty of the given blocks, by simulation. */
export function difficultyByTable(blocks: ReadonlyArray<{ table_id: number; difficulty_bits: string }>): Map<number, number> {
  const all = new Map<number, number[]>();
  for (const b of blocks) {
    const bits = Number(b.difficulty_bits);
    if (Number.isFinite(bits)) all.set(b.table_id, [...(all.get(b.table_id) ?? []), bits]);
  }
  return new Map([...all].map(([id, v]) => [id, v.sort((a, b) => a - b)[Math.floor(v.length / 2)]!]));
}

export interface Estimate {
  /** Part of the network, 0 to 1, averaged over the simulations. */
  part: number;
  blocksPerDay: number;
  sharesPerDay: number;
  swnmPerDay: number;
}

/** `rows`: the speed of the machine (runs per second) and the difficulty (bits) of each simulation in the draw. */
export function estimate(rows: ReadonlyArray<{ speed: number; bits: number }>, height: number): Estimate {
  const part = rows.length ? rows.reduce((s, r) => s + Math.min(1, (Math.max(0, r.speed) * TARGET_BLOCK_TIME) / 2 ** r.bits), 0) / rows.length : 0;
  return {
    part,
    blocksPerDay: part * BLOCKS_PER_DAY,
    sharesPerDay: part * BLOCKS_PER_DAY * SHARES_PER_BLOCK,
    swnmPerDay: part * BLOCKS_PER_DAY * subsidyAt(height) * (MINER_BPS / 10_000),
  };
}

/** A figure with as many decimals as it needs, three significant digits below 100. */
export function readable(x: number): string {
  if (!(x > 0)) return "0";
  if (x < 0.001) return "under 0.001";
  if (x >= 100) return Math.round(x).toLocaleString("en-US");
  return String(Number(x.toPrecision(3)));
}
