// Chain figures derived from public block data, shared by the header strip and the terminal.

export interface RatePoint {
  height: number;
  timestamp: number;
  /** Difficulty L in bits, as the API serves it. */
  difficulty_bits: string;
}

/**
 * Network attempts per second (an estimate): an attempt wins a block with probability about 2^−L
 * (§6.8), so the work of every block after the first, divided by the seconds between the first and
 * the last. `null` without two blocks at least one second apart. Points are oldest first. The
 * genesis block is not mined and is left out.
 */
export function attemptRate(all: RatePoint[]): number | null {
  const points = all.filter((p) => p.height > 0);
  const first = points[0];
  const last = points[points.length - 1];
  if (!first || !last) return null;
  const seconds = last.timestamp - first.timestamp;
  if (!(seconds > 0)) return null;
  const work = points.slice(1).reduce((sum, p) => sum + 2 ** Number(p.difficulty_bits), 0);
  return work / seconds;
}

/**
 * A rate in hashes per second with the usual prefixes (H/s, kH/s, MH/s, GH/s, TH/s, PH/s, EH/s).
 * Here one hash is one attempt: one run of a table's simulator plus the final hash condition
 * (docs/HASHRATE.md). It is not comparable with the hashes of another chain.
 */
export function formatRate(rate: number | null): string {
  if (rate === null || !Number.isFinite(rate)) return "not enough blocks";
  const units = ["H/s", "kH/s", "MH/s", "GH/s", "TH/s", "PH/s", "EH/s"];
  let value = rate;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${value.toLocaleString("en-US", { maximumFractionDigits: 2 })} ${units[unit]}`;
}

export interface BlockFigures {
  height: number;
  timestamp: number;
  share_count: number;
}

export interface WindowStats {
  blocks: number;
  /** Shares paid by these blocks. */
  shares: number;
  sharesPerBlock: number;
  /** Seconds, `null` with fewer than two mined blocks. */
  meanBlockSeconds: number | null;
}

/** Figures over a run of consecutive blocks, in any order. */
export function windowStats(blocks: BlockFigures[]): WindowStats {
  const sorted = [...blocks].sort((a, b) => a.height - b.height);
  const shares = sorted.reduce((n, b) => n + b.share_count, 0);
  // The wait between the genesis block, which is not mined, and block 1 is not a block time.
  const mined = sorted.filter((b) => b.height > 0);
  const first = mined[0];
  const last = mined[mined.length - 1];
  return {
    blocks: sorted.length,
    shares,
    sharesPerBlock: sorted.length ? shares / sorted.length : 0,
    meanBlockSeconds:
      first && last && mined.length > 1 ? (last.timestamp - first.timestamp) / (mined.length - 1) : null,
  };
}
