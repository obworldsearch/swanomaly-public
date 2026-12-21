// The growth of the distinct addresses the chain has shown (GET /v1/network/history). Types and a reader, kept apart from
// the generated schema so that they can be used before the document is regenerated; the shapes follow
// crates/public-api/src/network_history.rs. An address is a payout or account string a block or a transaction named: one
// person can use several, so none of these figures counts people or holders of funds.
import { ApiError } from "./index.ts";

/** Distinct addresses by role. The roles overlap: an address that won a block and holds a share is in both. */
export interface AddressRoles {
  miners: number;
  share_holders: number;
  senders: number;
  recipients: number;
}

/** Which role revealed an address first, in the order miner, share holder, sender, recipient (inside one block). */
export type FirstRole = "miner" | "share_holder" | "sender" | "recipient";

/** One bucket of the cumulative series: the blocks up to and including `height`. */
export interface AddressPoint {
  height: number;
  timestamp: number;
  total: number;
  roles: AddressRoles;
  /** Addresses first seen in this bucket. */
  new: number;
  /** Those addresses by the first role they were seen in: they add up to `new`. */
  born: AddressRoles;
}

/** New addresses over a span of blocks ending at the tip. */
export interface AddressSpan {
  blocks: number;
  seconds: number;
  new: number;
}

export interface FirstSeen {
  address: string;
  height: number;
  timestamp: number;
  role: FirstRole;
}

export interface NetworkHistory {
  /** Last block the figures include. */
  height: number;
  tip: number;
  /** False while the first scan of a long chain is unfinished: the figures are exact through `height` only. */
  complete: boolean;
  timestamp: number;
  /** Distinct addresses seen through `height`: equal to `addresses_seen` of `/v1/network` at the same tip. */
  total: number;
  roles: AddressRoles;
  /** First sightings in the blocks of the 24 hours before the last scanned block. */
  last_day: AddressSpan;
  /** First sightings in the last 720 blocks. */
  last_window: AddressSpan;
  blocks_per_point: number;
  points: AddressPoint[];
  /** Newest first. */
  latest: FirstSeen[];
}

/** Reads the address history. `points` asks for a series of that many buckets (8 to 240). Throws an ApiError when the API refuses (404: no block yet, 503: the first scan has not read a block yet). */
export async function networkHistory(baseUrl: string, options: { points?: number; fetch?: typeof fetch } = {}): Promise<NetworkHistory> {
  const doFetch = options.fetch ?? globalThis.fetch.bind(globalThis);
  const q = options.points === undefined ? "" : `?points=${encodeURIComponent(String(options.points))}`;
  const r = await doFetch(baseUrl.replace(/\/+$/, "") + "/v1/network/history" + q, { headers: { accept: "application/json" } });
  const text = await r.text();
  if (!r.ok) {
    let message = text;
    try {
      message = (JSON.parse(text) as { error?: string }).error ?? text;
    } catch {
      // not JSON: keep the text
    }
    throw new ApiError(r.status, message);
  }
  return JSON.parse(text) as NetworkHistory;
}
