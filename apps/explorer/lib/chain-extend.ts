// Extending a run of blocks to the tip of the chain. Pure apart from its reader, so the tests can drive it.
import type { ChainBlock } from "./chain.ts";

const PAGE = 100;

interface Reader {
  blocks: (page: { before?: number; limit?: number }) => Promise<ChainBlock[]>;
}

/** Extends `have` (oldest first) to the chain's tip. A block whose hash changed means a reorganisation: what is above the split is read again. */
export async function extend(have: readonly ChainBlock[], reader: Reader, keep: number): Promise<ChainBlock[]> {
  const known = new Map(have.map((b) => [b.height, b] as const));
  const fresh: ChainBlock[] = [];
  let before: number | undefined;
  for (;;) {
    const page = await reader.blocks(before === undefined ? { limit: PAGE } : { before, limit: PAGE });
    if (page.length === 0) break;
    let met = false;
    for (const b of page) {
      if (known.get(b.height)?.hash === b.hash) {
        met = true;
        break;
      }
      fresh.push(b);
    }
    const oldest = page[page.length - 1]!.height;
    if (met || oldest <= 0 || fresh.length >= keep) break;
    before = oldest;
  }
  const from = fresh.length ? fresh[fresh.length - 1]!.height : Infinity;
  return [...have.filter((b) => b.height < from), ...fresh.reverse()].slice(-keep);
}
