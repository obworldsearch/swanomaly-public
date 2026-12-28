// The latest blocks of the chain, kept in the memory of this server and extended as the chain moves, so that the pages that show the
// whole chain (its 3D object, the winners, the activity of every simulation) do not read it again for each visitor.
import { createClient } from "@swanomaly/sdk";

import { serverFetch } from "./api.ts";
import { extend } from "./chain-extend.ts";
import { type ChainBlock, lite } from "./chain.ts";
import { type ChainPack, pack } from "./pack.ts";

/** Blocks kept: about a week of the chain. Older ones are on the paged list. */
export const KEPT = 5_000;
const FRESH_MS = 4_000;

let blocks: ChainBlock[] = [];
let packed: ChainPack | null = null;
let read = 0;
let running: Promise<ChainPack | null> | null = null;

/** The latest blocks, or null when the API gives none. Several visitors at once share one read. */
export function chainPack(): Promise<ChainPack | null> {
  if (packed && Date.now() - read < FRESH_MS) return Promise.resolve(packed);
  running ??= (async () => {
    try {
      const baseUrl = process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
      const client = createClient({ baseUrl, fetch: serverFetch });
      const next = await extend(blocks, { blocks: (p) => client.blocks(p).then((l) => l.map(lite)) }, KEPT);
      if (next.length > 0) {
        blocks = next;
        packed = pack(next);
        read = Date.now();
      }
    } catch {
      // The API did not answer: the last known state is served, or nothing when there is none.
    } finally {
      running = null;
    }
    return packed;
  })();
  return running;
}
