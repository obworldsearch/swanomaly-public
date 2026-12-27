// Who won the latest blocks: a count per winning address, from public chain data only.

export interface MinerRow {
  address: string;
  /** Blocks won in the window. */
  blocks: number;
  /** Tenths of a percent of the window's blocks (an integer, so no floating-point formatting surprises). */
  permille: number;
  /** Height of the latest block this address won. */
  latest: number;
}

/** The winners of `blocks` (any order), most blocks first; ties go to the more recent winner, then to the address.
 * The genesis block (height 0) was won by nobody and is left out. */
export function tally(all: readonly { height: number; miner: string }[]): MinerRow[] {
  const blocks = all.filter((b) => b.height > 0);
  const byAddress = new Map<string, { blocks: number; latest: number }>();
  for (const b of blocks) {
    const row = byAddress.get(b.miner) ?? { blocks: 0, latest: 0 };
    row.blocks += 1;
    row.latest = Math.max(row.latest, b.height);
    byAddress.set(b.miner, row);
  }
  const total = blocks.length;
  return [...byAddress.entries()]
    .map(([address, r]) => ({ address, blocks: r.blocks, permille: total === 0 ? 0 : Math.round((r.blocks * 1000) / total), latest: r.latest }))
    .sort((a, b) => b.blocks - a.blocks || b.latest - a.latest || (a.address < b.address ? -1 : 1));
}

/** "37.5 %" from tenths of a percent. */
export function percent(permille: number): string {
  return `${Math.floor(permille / 10)}.${permille % 10} %`;
}
