// Network, node and pool settings: endpoint checks written for people, and the presets of each network.
import type { Config, MainnetInfo } from "./commands.ts";

export const PRESETS: Record<"testnet" | "devnet", Pick<Config, "node" | "api">> = {
  testnet: { node: "https://node-us-central.swanomaly.org", api: "https://api.swanomaly.org" },
  devnet: { node: "http://127.0.0.1:28546", api: "http://127.0.0.1:38550" },
};

/** The standard endpoints of a network. The mainnet's come from the build (the core), and are empty while it is not open. */
export function presetFor(network: Config["network"], mainnet?: MainnetInfo | null): Pick<Config, "node" | "api"> {
  if (network !== "mainnet") return PRESETS[network];
  return { node: mainnet?.open ? (mainnet.node ?? "") : "", api: mainnet?.open ? (mainnet.api ?? "") : "" };
}

/** What stops this build from joining a network, in plain words; `null` when it can. */
export function networkClosed(network: Config["network"], mainnet?: MainnetInfo | null): string | null {
  if (network !== "mainnet" || mainnet?.open) return null;
  const what = mainnet?.missing?.length ? ` Still to set: ${mainnet.missing.join(", ")}.` : "";
  return `The mainnet is not open in this version of the app yet.${what} This version cannot mine or hold a wallet on the mainnet: download the launch version.`;
}

/** The endpoints of a network, keeping the rest of the settings. */
export function withNetwork(c: Config, network: Config["network"], mainnet?: MainnetInfo | null): Config {
  return { ...c, network, ...presetFor(network, mainnet) };
}

/** `null` when the text is an http or https address, else what to fix. */
export function endpointProblem(text: string, what: string): string | null {
  const t = text.trim();
  if (!t) return `Enter the ${what}.`;
  try {
    const u = new URL(t);
    if (u.protocol !== "http:" && u.protocol !== "https:") return `The ${what} starts with http:// or https://.`;
    if (!u.hostname) return `The ${what} needs a host name.`;
    return null;
  } catch {
    return `The ${what} is not a valid address. It looks like https://node.example.org:28546.`;
  }
}

/** Whether both endpoints are the ones of a preset network. */
export function usesPreset(c: Pick<Config, "network" | "node" | "api">, mainnet?: MainnetInfo | null): boolean {
  const p = presetFor(c.network, mainnet);
  return c.node === p.node && c.api === p.api;
}

/** The address prefix of a network, for the hints: "dswnm1…" on devnet, "tswnm1…" on testnet, "swnm1…" on mainnet. */
export function addressPrefix(network: string): string {
  return network === "devnet" ? "dswnm1" : network === "mainnet" ? "swnm1" : "tswnm1";
}

/** Light check of an address typed in a field: right prefix, no spaces. The core checks the checksum. */
export function addressProblem(text: string, network: string): string | null {
  const t = text.trim();
  if (!t) return null;
  if (/\s/.test(t)) return "An address has no spaces. Copy it again from its owner.";
  if (!t.startsWith(addressPrefix(network))) return `A ${network} address starts with ${addressPrefix(network)}.`;
  return null;
}
