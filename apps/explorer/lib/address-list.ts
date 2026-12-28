// The whole list of addresses of the public API (GET /v1/addresses), read page by page.
import type { Role } from "./wallets.ts";

export interface Listed {
  height: number;
  total: number;
  /** A balance is null when the node gave none for that address. */
  addresses: { address: string; balance: number | null; spendable: number | null; first_height: number; roles: Role[] }[];
}

/** Addresses of one page, the most the API gives. */
const PAGE = 500;
const MOST = 20_000;

/** Every address, or null when this API has no such list. */
export async function readAddresses(base: string, get: typeof fetch): Promise<Listed | null> {
  const all: Listed["addresses"] = [];
  for (;;) {
    const r = await get(`${base}/v1/addresses?limit=${PAGE}&offset=${all.length}`);
    if (!r.ok) return null;
    const page = (await r.json()) as Listed;
    all.push(...page.addresses);
    if (page.addresses.length === 0 || all.length >= page.total || all.length >= MOST) return { ...page, addresses: all };
  }
}

/** The addresses whose balance is known: one the node did not give is left out, never shown as zero. */
export function withBalance(list: Listed["addresses"]): (Listed["addresses"][number] & { balance: number; spendable: number })[] {
  return list.flatMap((a) => (a.balance === null || a.spendable === null ? [] : [{ ...a, balance: a.balance, spendable: a.spendable }]));
}
