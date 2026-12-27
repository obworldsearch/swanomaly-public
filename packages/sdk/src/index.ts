// @swanomaly/sdk — typed client of the Swanomaly public API (§17.7, ADR 0040). The types come from
// crates/public-api/openapi.json (`pnpm run generate`; `check-generated` keeps them in step).
// Public data only (§7.2): rarity is unitless bits, amounts are cygnets.
import type { components } from "./schema.ts";

export type Block = components["schemas"]["Block"];
export type BlockDetail = components["schemas"]["BlockDetail"];
export type Transaction = components["schemas"]["Transaction"];
export type Share = components["schemas"]["Share"];
export type Account = components["schemas"]["Account"];
export type Status = components["schemas"]["Status"];
export type Table = components["schemas"]["Table"];
export type Rewards = components["schemas"]["Rewards"];
export type BlockReward = Rewards["blocks"][number];
export type ShareReward = Rewards["shares"][number];
export type Network = components["schemas"]["Network"];
export type Supply = components["schemas"]["Supply"];
export type Ai = components["schemas"]["Ai"];
export type AiModel = components["schemas"]["AiModel"];
export type AiWindow = components["schemas"]["AiWindow"];
export type Proof = components["schemas"]["Proof"];
export type Contribution = components["schemas"]["Contribution"];
export type AiWeights = components["schemas"]["AiWeights"];
/** A running sponsorship campaign (GET /v1/sponsorships); `id` is the id of its SponsorTable transaction. */
export interface Sponsorship {
  id: string;
  table_id: number;
  weight: number;
  start_height: number;
  end_height: number;
  pool_remaining: number;
}

/** A non-success answer of the API, with its HTTP status. */
export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}

export interface ClientOptions {
  /** API origin, for example `https://api.swanomaly.example` (placeholder, §25). */
  baseUrl: string;
  /** Fetch implementation (defaults to the global one). */
  fetch?: typeof fetch;
}

export interface Page {
  before?: number;
  limit?: number;
}

/** A message of the block stream: a new block, or a rollback to a height. */
export type StreamMessage = { kind: "block"; block: Block } | { kind: "reorg"; height: number };

export interface Client {
  status(): Promise<Status>;
  blocks(page?: Page): Promise<Block[]>;
  block(id: number | string): Promise<BlockDetail>;
  transaction(id: string): Promise<Transaction>;
  account(address: string): Promise<Account>;
  addressTransactions(address: string, limit?: number): Promise<Transaction[]>;
  /** Mining rewards of an address: blocks it won and shares paid to it (§17.3 Earnings). */
  rewards(address: string, page?: Page): Promise<Rewards>;
  /** Network statistics over the latest blocks (explorer Network page). */
  network(): Promise<Network>;
  /** Supply at the node's tip, in cygnets (ADR 0106). */
  supply(): Promise<Supply>;
  /** The AI model of every table that has one and its public held-out score by window of 720 blocks (ADR 0142). */
  ai(): Promise<Ai>;
  /** Network contribution counts, if the founder publishes them (ADR 0107). */
  contribution(): Promise<Contribution>;
  /** The weights of a table's AI model after a block (the tip when `height` is absent). An ApiError 404 says the table has no model or the height is no longer kept. */
  aiWeights(tableId: number, height?: number): Promise<AiWeights>;
  /** The sponsorship campaigns that are running, of one table when `tableId` is given. */
  sponsorships(tableId?: number): Promise<Sponsorship[]>;
  /** Data to re-check up to 25 blocks from height `from`, oldest first: header, trace digest, nonce, paid shares, rewards (ADR 0106, ADR 0139). */
  proofs(from: number, limit?: number): Promise<Proof[]>;
  /** The Table Registry, public fields only. */
  tables(): Promise<Table[]>;
  /** Broadcasts a signed transaction (Borsh, hex); resolves to its id. */
  broadcast(rawHex: string): Promise<string>;
  /** The WebSocket URL of the block stream, replaying from `from` when given. */
  streamUrl(from?: number): string;
}

function query(params: Record<string, number | undefined>): string {
  const q = Object.entries(params).filter((e): e is [string, number] => e[1] !== undefined);
  return q.length ? "?" + q.map(([k, v]) => `${k}=${encodeURIComponent(String(v))}`).join("&") : "";
}

/** Creates a client. */
export function createClient(options: ClientOptions): Client {
  const base = options.baseUrl.replace(/\/+$/, "");
  const doFetch = options.fetch ?? globalThis.fetch.bind(globalThis);
  async function call<T>(method: "GET" | "POST", path: string, body?: unknown): Promise<T> {
    const init: RequestInit = { method, headers: { accept: "application/json" } };
    if (body !== undefined) {
      init.headers = { accept: "application/json", "content-type": "application/json" };
      init.body = JSON.stringify(body);
    }
    const r = await doFetch(base + path, init);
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
    return JSON.parse(text) as T;
  }
  const seg = (s: string) => encodeURIComponent(s);
  return {
    status: () => call<Status>("GET", "/v1/status"),
    blocks: (page = {}) => call<Block[]>("GET", "/v1/blocks" + query({ before: page.before, limit: page.limit })),
    block: (id) => call<BlockDetail>("GET", `/v1/blocks/${seg(String(id))}`),
    transaction: (id) => call<Transaction>("GET", `/v1/tx/${seg(id)}`),
    account: (address) => call<Account>("GET", `/v1/address/${seg(address)}`),
    addressTransactions: (address, limit) =>
      call<Transaction[]>("GET", `/v1/address/${seg(address)}/txs` + query({ limit })),
    rewards: (address, page = {}) =>
      call<Rewards>("GET", `/v1/address/${seg(address)}/rewards` + query({ before: page.before, limit: page.limit })),
    network: () => call<Network>("GET", "/v1/network"),
    supply: () => call<Supply>("GET", "/v1/supply"),
    ai: () => call<Ai>("GET", "/v1/ai"),
    contribution: () => call<Contribution>("GET", "/v1/contribution"),
    aiWeights: (tableId, height) => call<AiWeights>("GET", `/v1/ai/${seg(String(tableId))}/weights` + query({ height })),
    sponsorships: (tableId) => call<Sponsorship[]>("GET", "/v1/sponsorships" + query({ table_id: tableId })),
    proofs: (from, limit) => call<Proof[]>("GET", "/v1/proofs" + query({ from, limit })),
    tables: () => call<Table[]>("GET", "/v1/tables"),
    broadcast: async (rawHex) => (await call<{ id: string }>("POST", "/v1/tx", { raw: rawHex })).id,
    streamUrl: (from) => base.replace(/^http/, "ws") + "/v1/stream" + query({ from }),
  };
}

/** Parses one stream message. */
export function parseStreamMessage(text: string): StreamMessage {
  const v = JSON.parse(text) as Partial<Block> & { reorg?: number };
  if (typeof v.reorg === "number") return { kind: "reorg", height: v.reorg };
  return { kind: "block", block: v as Block };
}

/** "1 in 2^bits attempts" for a rarity or difficulty in bits (§17.1). */
export function oneIn(bits: string): string {
  return `1 in 2^${bits} attempts`;
}

export * from "./network-history.ts";
