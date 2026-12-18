// The fields of a block the lists and figures read. The server passes only these to the browser, not the whole record.
import type { Block } from "@swanomaly/sdk";

export type ChainBlock = Pick<Block, "height" | "hash" | "timestamp" | "table_id" | "rarity_bits" | "difficulty_bits" | "miner" | "tx_count" | "share_count">;

export const lite = (b: Block): ChainBlock => ({
  height: b.height,
  hash: b.hash,
  timestamp: b.timestamp,
  table_id: b.table_id,
  rarity_bits: b.rarity_bits,
  difficulty_bits: b.difficulty_bits,
  miner: b.miner,
  tx_count: b.tx_count,
  share_count: b.share_count,
});

/** The registry fields the pages read. */
export interface TableLite {
  table_id: number;
  code: string;
  name: string;
  family: string;
  status: string;
}
