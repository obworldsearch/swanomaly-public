// Launch values of a build: which network the app is built for and where its API is. Pure, so the rules are tested.
//
// The mainnet takes the place of the testnet on the same servers (an internal working paper): `MAINNET_API` is the address
// the desktop app and the miner hold (`LAUNCH_API`, crates/swanomaly-miner/src/launch.rs; a test keeps them equal). A server that still
// carries another chain refuses a mainnet address, and the wallet says so. The coin type of the mainnet is set (ADR 0159).
import type { Network } from "@swanomaly/wallet";

/** The public API of the mainnet; `null` would close the mainnet in the app ("not open yet"). */
export const MAINNET_API: string | null = "https://api.swanomaly.org";
/** The public API of the testnet. */
export const TESTNET_API = "https://api.swanomaly.org";
/** The local devnet API as an Android emulator sees the host computer. */
export const DEVNET_API = "http://10.0.2.2:38550";

/** The network of a build: `EXPO_PUBLIC_SWANOMALY_NETWORK` (devnet when not set); a name that is not one of the three is an error, never a silent devnet. */
export function buildNetwork(name: string | undefined): Network {
  const n = (name ?? "").trim().toLowerCase();
  if (n === "") return "devnet";
  if (n === "devnet" || n === "testnet" || n === "mainnet") return n;
  throw new Error(`Unknown network "${name}" in the build settings: use devnet, testnet or mainnet.`);
}

/**
 * The API a fresh install starts with; the browser build is served by the same origin as its API. `testApi`
 * (`EXPO_PUBLIC_SWANOMALY_API`) points a trial build at a local test network; only a devnet build listens to it.
 */
export function defaultApi(network: Network, web: boolean, mainnetApi: string | null = MAINNET_API, testApi?: string): string {
  if (web) return "";
  if (network === "mainnet") return mainnetApi ?? "";
  if (network === "testnet") return TESTNET_API;
  return testApi?.trim() || DEVNET_API;
}

/** Why a build cannot open its network, in plain words; `null` when it can. */
export function closedReason(network: Network, mainnetApi: string | null = MAINNET_API): string | null {
  if (network !== "mainnet" || mainnetApi !== null) return null;
  return "The mainnet is not open in this version of the app yet. Your wallet and your funds are not affected: install the update when the mainnet opens.";
}
