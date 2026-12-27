// The launch banner of the website, the explorer and the web wallet, and the one rule for when it goes away. Until the mainnet really
// works, no live data is expected: pages say so instead of showing an error or a zero.

/** The first late instant: a link posted during the whole minute 23:59 UTC of 25 December still counts (ADR 0147). */
export const LINK_CLOSE_AT = Date.UTC(2026, 11, 26);

/** The founder's words (25 December 2026), shown as given. */
export const MAINNET_BANNER = {
  title: "Mainnet Launch — December 27, 2026",
  linking: [
    "Swanomaly is transitioning to mainnet. The public testnet has successfully concluded, and live network data is temporarily unavailable.",
    "Testnet address linking remains open until December 25, 23:59 UTC.",
  ],
  closed: [
    "The public testnet has successfully concluded. Address linking is now closed. Final preparations for the Swanomaly mainnet are underway.",
    "Live network data will resume once mainnet launches.",
  ],
} as const;

/** What stands where chain data would be while none is expected. */
export const NO_DATA = {
  title: "Live network data is temporarily unavailable",
  body: "Live network data will resume once mainnet launches.",
} as const;

/** Each app answers its own state here, so a page left open changes by itself. */
export const STATE_PATH = "/mainnet-state";

export interface MainnetState {
  /** The mainnet is really working: the banner and the placeholders are gone. */
  live: boolean;
  /** Addresses can still be linked. */
  linking: boolean;
  /** Time left until linking closes, by the server's clock; null once closed. */
  closesInMs: number | null;
}

/** A chain whose latest block is older than this is not at work (a stopped node, or old data served again). */
const FRESH_MS = 6 * 3_600_000;
/** How long a "not yet" answer is reused before the API is asked again. */
const RECHECK_MS = 15_000;

/**
 * True when these answers of /v1/network and /v1/blocks show the real mainnet at work: a node that says "mainnet", a block above the
 * genesis, mined after linking closed and recently. A testnet, a devnet, a silent node and old blocks are all "not yet".
 */
export function operational(network: unknown, blocks: unknown, now: number): boolean {
  const node = (network as { node?: { network?: unknown } | null } | null)?.node;
  const tip = Array.isArray(blocks) ? (blocks[0] as { height?: unknown; timestamp?: unknown } | undefined) : undefined;
  if (node?.network !== "mainnet" || typeof tip?.height !== "number" || typeof tip.timestamp !== "number") return false;
  const mined = tip.timestamp * 1000;
  return tip.height >= 1 && mined >= LINK_CLOSE_AT && now - mined <= FRESH_MS;
}

export interface WatchOptions {
  /** SWANOMALY_PHASE: "live" switches the notice off by hand. Any other value changes nothing. */
  override?: string | undefined;
  doFetch?: typeof fetch;
  clock?: () => number;
}

/**
 * The state of one server. Once the mainnet has been seen at work it stays "live" for good (until a restart), so that a later outage
 * is shown as an outage and never as a launch.
 */
export function mainnetWatch(apiBase: string, { override, doFetch = fetch, clock = Date.now }: WatchOptions = {}): () => Promise<MainnetState> {
  const base = apiBase.replace(/\/+$/, "");
  let live = override === "live";
  let checked = Number.NEGATIVE_INFINITY;
  let pending: Promise<void> | null = null;
  const read = async (path: string): Promise<unknown> => {
    const r = await doFetch(`${base}${path}`, { cache: "no-store", signal: AbortSignal.timeout(2500) });
    return r.ok ? r.json() : null;
  };
  return async () => {
    if (!live && clock() - checked >= RECHECK_MS) {
      pending ??= Promise.all([read("/v1/network"), read("/v1/blocks?limit=1")])
        .then(([network, blocks]) => {
          live = operational(network, blocks, clock());
        })
        .catch(() => undefined)
        .finally(() => {
          checked = clock();
          pending = null;
        });
      await pending;
    }
    const left = LINK_CLOSE_AT - clock();
    const linking = !live && left > 0;
    return { live, linking, closesInMs: linking ? left : null };
  };
}
