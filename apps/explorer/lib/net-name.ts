// Which network an address or a prefix belongs to. Pages that show testnet data say so: the testnet keeps its own tables and
// its own addresses (prefix `tswnm1`), and the mainnet's start with `swnm1`.
export type NetworkName = { id: "mainnet" | "testnet" | "devnet"; label: "Mainnet" | "Testnet" | "Devnet" };

const NAMES: Record<string, NetworkName> = {
  swnm: { id: "mainnet", label: "Mainnet" },
  tswnm: { id: "testnet", label: "Testnet" },
  dswnm: { id: "devnet", label: "Devnet" },
};

/** The network of a human-readable prefix ("swnm", "tswnm", "dswnm"), or null. */
export function networkOfPrefix(prefix: string | null | undefined): NetworkName | null {
  return (prefix && NAMES[prefix.toLowerCase()]) || null;
}

/** The network of an address text ("swnm1...", "tswnm1..."), or null when it has no known prefix. */
export function networkOfAddress(address: string | null | undefined): NetworkName | null {
  const at = address?.indexOf("1") ?? -1;
  return address && at > 0 ? networkOfPrefix(address.slice(0, at)) : null;
}
