// The fields of a block the home page uses. The server passes only these to the browser, not the whole record.
import type { Block } from "@swanomaly/sdk";

export type BlockLite = Pick<Block, "height" | "table_id" | "miner" | "share_count" | "rarity_bits" | "timestamp">;

export const lite = (b: Block): BlockLite => ({ height: b.height, table_id: b.table_id, miner: b.miner, share_count: b.share_count, rarity_bits: b.rarity_bits, timestamp: b.timestamp });
