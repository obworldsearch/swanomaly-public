// Server-side reads of the network pages: the address history and the name of the network the explorer is showing.
import { networkHistory } from "@swanomaly/sdk";

import { api } from "./api.ts";
import { networkOfAddress, networkOfPrefix, type NetworkName } from "./net-name.ts";
import type { NetworkHistory } from "./net-history.ts";

/** The history, or null when the API has none to give (an older API, no block yet, or the first scan still starting). */
export async function loadNetworkHistory(points = 120): Promise<NetworkHistory | null> {
  const base = process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
  return networkHistory(base, {
    points,
    fetch: (input, init) => fetch(input, { ...init, cache: "no-store", signal: init?.signal ?? AbortSignal.timeout(8000) }),
  }).catch(() => null);
}


/** The network the API serves (mainnet, testnet or devnet), from its node's address prefix, else from the latest winner's address; null when neither is known. */
export async function detectNetwork(): Promise<NetworkName | null> {
  const client = api();
  const fromNode = await client.network().then((n) => (n.node ? networkOfPrefix(n.node.network) : null)).catch(() => null);
  if (fromNode) return fromNode;
  return client.blocks({ limit: 1 }).then((b) => (b[0] ? networkOfAddress(b[0].miner) : null)).catch(() => null);
}
