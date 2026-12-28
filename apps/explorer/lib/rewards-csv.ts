// Every mining reward of an address, read page by page from the public API, for the CSV file of the address page.
import type { RewardsInput } from "@swanomaly/ui";

export const REWARDS_PAGE = 100;
/** At most this many reads for one file: 10,000 blocks won and as many share payments. A longer history says that it is cut. */
export const REWARDS_READS = 100;

type Read = (page: { before?: number; limit: number }) => Promise<RewardsInput>;

/** True when the API states what each block paid its builder for the shares it lists: without it the amounts would be too low. */
export const complete = (r: RewardsInput): boolean => r.blocks.every((b) => b.listing_reward !== undefined);

/**
 * The two lists of an answer stop at different heights: below the higher of the two ends one of them is not read yet, so only what is above it
 * is kept, and the next read starts there.
 */
export async function allRewards(read: Read, reads = REWARDS_READS): Promise<{ rewards: RewardsInput; cut: boolean }> {
  const blocks: RewardsInput["blocks"][number][] = [];
  const shares: RewardsInput["shares"][number][] = [];
  let before: number | undefined;
  for (let i = 0; i < reads; i++) {
    const r = await read({ limit: REWARDS_PAGE, ...(before === undefined ? {} : { before }) });
    const ends = [r.blocks, r.shares].filter((l) => l.length >= REWARDS_PAGE).map((l) => l.at(-1)!.height);
    const from = ends.length ? Math.max(...ends) : 0;
    blocks.push(...r.blocks.filter((b) => b.height >= from));
    shares.push(...r.shares.filter((s) => s.height >= from));
    if (!ends.length) return { rewards: { blocks, shares }, cut: false };
    before = from;
  }
  return { rewards: { blocks, shares }, cut: true };
}
