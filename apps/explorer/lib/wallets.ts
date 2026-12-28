// Every address the chain has shown, with its balance. The API lists them (/v1/addresses); an API without that list gives the
// winners and the newest addresses only, and the page then says how many are missing.
import { createClient, networkHistory } from "@swanomaly/sdk";

import { readAddresses, withBalance } from "./address-list.ts";
import { serverFetch } from "./api.ts";
import { chainPack } from "./chain-index.ts";
import { winners } from "./pack.ts";
import { pooled, remember } from "@swanomaly/ui/remember";

export type Role = "miner" | "share_holder" | "sender" | "recipient";

export interface Wallet {
  address: string;
  balance: number;
  spendable: number;
  /** The block that first showed it; null when it is not known. */
  first: number | null;
  roles: Role[];
  won: number;
}

export interface Wallets {
  /** Largest balance first. */
  list: Wallet[];
  /** Addresses the chain has shown. */
  total: number;
  /** Sum of the balances listed. */
  held: number;
  height: number | null;
}

const base = () => process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";

const order = (a: Wallet, b: Wallet) => b.balance - a.balance || (a.address < b.address ? -1 : 1);

export const readWallets = remember<Wallets>(20_000, async () => {
  const p = await chainPack();
  const won = new Map(p ? winners(p).map((w) => [w.address, w.blocks] as const) : []);
  const full = await readAddresses(base(), serverFetch).catch(() => null);
  if (full) {
    const list = withBalance(full.addresses)
      .map((a): Wallet => ({ address: a.address, balance: a.balance, spendable: a.spendable, first: a.first_height, roles: a.roles, won: won.get(a.address) ?? 0 }))
      .sort(order);
    return { list, total: full.total, held: list.reduce((s, a) => s + a.balance, 0), height: full.height };
  }
  const client = createClient({ baseUrl: base(), fetch: serverFetch });
  const h = await networkHistory(base(), { points: 8, fetch: serverFetch }).catch(() => null);
  const newest = new Map((h?.latest ?? []).map((l) => [l.address, l] as const));
  const known = [...new Set([...won.keys(), ...newest.keys()])];
  if (known.length === 0) throw new Error("no address known");
  const accounts = await pooled(known, 6, (a) => client.account(a));
  const list = known
    .flatMap((address, i): Wallet[] => {
      const a = accounts[i];
      const seen = newest.get(address);
      return a ? [{ address, balance: a.balance, spendable: a.spendable, first: seen?.height ?? null, roles: won.has(address) ? ["miner"] : seen ? [seen.role] : [], won: won.get(address) ?? 0 }] : [];
    })
    .sort(order);
  if (list.length === 0) throw new Error("no balance read");
  return { list, total: h?.total ?? list.length, held: list.reduce((s, a) => s + a.balance, 0), height: h?.height ?? null };
});
