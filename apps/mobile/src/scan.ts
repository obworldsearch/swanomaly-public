// What a scanned QR code holds (§17.4): an address of this network (bare or as a
// `swanomaly:<address>?amount=<SWNM>` link), or a rig pairing code. Pure, unit-tested.

export type Scanned =
  | { kind: "address"; address: string; amount?: string | undefined }
  | { kind: "pairing"; code: string }
  | { kind: "unknown" };

const PREFIX: Record<string, string> = { devnet: "dswnm1", testnet: "tswnm1", mainnet: "swnm1" };

export function parseScan(text: string, network: string): Scanned {
  const t = text.trim();
  if (/^swanomaly-pair:v1:/.test(t)) return { kind: "pairing", code: t };
  const prefix = PREFIX[network];
  if (!prefix) return { kind: "unknown" };
  const m = /^(?:swanomaly:)?([a-z0-9]+)(?:\?(.*))?$/i.exec(t);
  if (!m) return { kind: "unknown" };
  const address = m[1]!.toLowerCase();
  // Bech32m: the prefix, then at least 38 characters of the data alphabet.
  if (!address.startsWith(prefix) || !/^[02-9ac-hj-np-z]{38,}$/.test(address.slice(prefix.length))) return { kind: "unknown" };
  const amount = new URLSearchParams(m[2] ?? "").get("amount") ?? undefined;
  return { kind: "address", address, amount: amount && /^\d{1,9}(\.\d{1,8})?$/.test(amount) ? amount : undefined };
}
