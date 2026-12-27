// The browser's view of the public API, through the same-origin bridge (app/api/v1). Amounts stay
// below 2^53 cygnets (the supply cap is 2e15), so JSON numbers are exact.
import type { RewardsInput } from "@swanomaly/ui";
import type { VaultRecord } from "@swanomaly/wallet";
import { unlock } from "@swanomaly/wallet";

import { passkeyPrf } from "./passkey.ts";

export interface Account {
  address: string;
  balance: number;
  spendable: number;
  nonce: number;
  multisig: boolean;
}

export interface Tx {
  id: string;
  height: number;
  sender: string;
  nonce: number;
  fee: number;
  kind: string;
  recipient: string | null;
  amount: number | null;
  memo: string | null;
}

async function json<T>(r: Response): Promise<T> {
  const body = (await r.json().catch(() => ({}))) as T & { error?: string };
  if (!r.ok) throw new Error(body.error ?? `the network answered ${r.status}`);
  return body;
}

export interface Status {
  height: number;
  hash: string;
}

export interface BlockInfo {
  height: number;
  hash: string;
  timestamp: number;
  confirmations: number;
}

export const status = () => fetch("/api/v1/status", { cache: "no-store" }).then((r) => json<Status>(r));
export const blockAt = (height: number) =>
  fetch(`/api/v1/blocks/${height}`, { cache: "no-store" })
    .then((r) => json<{ block: BlockInfo }>(r))
    .then((b) => b.block);
export const account = (address: string) => fetch(`/api/v1/address/${address}`, { cache: "no-store" }).then((r) => json<Account>(r));
export const history = (address: string) => fetch(`/api/v1/address/${address}/txs?limit=50`, { cache: "no-store" }).then((r) => json<Tx[]>(r));

/** The public mining record of an address: blocks it won and shares paid to it, newest first (the latest 100 of each). */
export const rewards = (address: string) => fetch(`/api/v1/address/${address}/rewards?limit=100`, { cache: "no-store" }).then((r) => json<RewardsInput>(r));

export function broadcast(raw: string): Promise<{ id: string }> {
  return fetch("/api/v1/tx", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ raw }) }).then((r) =>
    json<{ id: string }>(r),
  );
}

/** Decrypts the vault with a password, or with the record's passkey when `password` is null. */
export async function openVault(record: VaultRecord, password: string | null): Promise<string> {
  if (record.source.kind === "passkey") {
    const salt = Uint8Array.from(atob(record.source.salt), (c) => c.charCodeAt(0));
    return unlock(record, await passkeyPrf(record.source.credentialId, salt));
  }
  if (password === null) throw new Error("enter the password");
  return unlock(record, password);
}
