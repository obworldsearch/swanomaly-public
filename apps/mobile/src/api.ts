// The public API (§18.1). Amounts stay below 2^53 cygnets, so JSON numbers are exact.

export interface Account {
  address: string;
  balance: number;
  spendable: number;
  nonce: number;
  /** The account has a multisig policy (after the conversion to a hybrid key, ADR 0134). */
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
  memo?: string | null;
}

export interface Block {
  height: number;
  hash: string;
  timestamp: number;
  table_id: number;
  miner: string;
  difficulty_bits: string;
}

export interface MinedBlock {
  height: number;
  hash: string;
  timestamp: number;
  table_id: number;
  reward: number;
}

async function json<T>(r: Response): Promise<T> {
  const body = (await r.json().catch(() => ({}))) as T & { error?: string };
  if (!r.ok) throw new Error(body.error ?? `the network answered ${r.status}`);
  return body;
}

export function api(base: string) {
  const b = base.replace(/\/$/, "");
  const get = <T>(path: string) => fetch(`${b}${path}`).then((r) => json<T>(r));
  return {
    account: (a: string) => get<Account>(`/v1/address/${a}`),
    history: (a: string) => get<Tx[]>(`/v1/address/${a}/txs?limit=30`),
    blocks: (limit = 20) => get<Block[]>(`/v1/blocks?limit=${limit}`),
    rewards: (a: string) => get<{ blocks: MinedBlock[] }>(`/v1/address/${a}/rewards?limit=100`),
    status: () => get<{ height: number; hash: string }>("/v1/status"),
    block: (id: string) => get<{ block: Block; transactions: Tx[] }>(`/v1/blocks/${id}`),
    broadcast: (raw: string) =>
      fetch(`${b}/v1/tx`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ raw }) }).then((r) => json<{ id: string }>(r)),
  };
}
