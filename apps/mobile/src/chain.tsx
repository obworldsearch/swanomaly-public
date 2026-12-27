// One poll of the chain for the whole unlocked wallet: both accounts, their histories and the tip. Every screen reads the same
// snapshot, so the balance, the activity and the confirmation of a payment never disagree. A failed poll keeps the last values
// and says so; a value that was never read stays null (it is never shown as zero).
import { type ReactNode, createContext, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";

import { type Account, type Tx, api } from "./api.ts";
import type { Ctx } from "./ctx.ts";
import { outbox } from "./outbox.ts";
import { type OutboxEntry, type TxLike, dueForRebroadcast, mergeActivity, otherNetworkMessage, stillPending } from "@swanomaly/wallet";

export interface Chain {
  hybrid: Account | null;
  classical: Account | null;
  hybridTxs: Tx[] | null;
  classicalTxs: Tx[] | null;
  /** Both histories merged, newest first; null until both were read. */
  txs: Tx[] | null;
  tip: number | null;
  /** The reason of the last failed poll; null when the last poll worked. */
  error: string | null;
  /** When the balance was last read (ms since the epoch); null if never. */
  updatedAt: number | null;
  refresh: () => void;
}

const ChainCtx = createContext<Chain | null>(null);

export const useChain = (): Chain => {
  const c = useContext(ChainCtx);
  if (!c) throw new Error("useChain outside ChainProvider");
  return c;
};

/** The words for a failed request: what happened and nothing raw. */
export function friendly(message: string | null): string {
  if (message === null) return "";
  const other = otherNetworkMessage(message);
  if (other) return other;
  return /unreachable|failed to fetch|network request failed|networkerror|load failed|abort|timed out/i.test(message) ? "The wallet cannot reach the network." : "The network answered with an error.";
}

export function useOutbox(): readonly OutboxEntry[] {
  return useSyncExternalStore(outbox.subscribe, outbox.all, outbox.all);
}

export function ChainProvider({ ctx, children, ms = 4_000 }: { ctx: Ctx; children: ReactNode; ms?: number }) {
  const [snap, setSnap] = useState<Omit<Chain, "refresh" | "txs">>({ hybrid: null, classical: null, hybridTxs: null, classicalTxs: null, tip: null, error: null, updatedAt: null });
  const reload = useRef<() => void>(() => {});
  const h = ctx.accounts.hybrid.address;
  const c = ctx.accounts.classical.address;
  const base = ctx.apiBase;

  useEffect(() => {
    const a = api(base);
    let live = true;
    const lastSent = new Map<string, number>();
    // A node forgets waiting payments when it restarts: hand the ones still not in a block to the network again.
    const resend = (chainTxs: readonly { id: string }[]) => {
      const now = Date.now();
      for (const e of dueForRebroadcast(stillPending(outbox.all(), chainTxs), lastSent, now)) {
        lastSent.set(e.id, now);
        void a.broadcast(e.raw!).catch(() => {}); // Already waiting, or already in a block: both answers are fine.
      }
    };
    const load = async () => {
      const r = await Promise.allSettled([a.account(h), a.history(h), a.account(c), a.history(c), a.status()]);
      if (!live) return;
      const ok = <T,>(x: PromiseSettledResult<T>) => (x.status === "fulfilled" ? x.value : undefined);
      const failed = r.find((x): x is PromiseRejectedResult => x.status === "rejected");
      if (r[1].status === "fulfilled" && r[3].status === "fulfilled") resend([...r[1].value, ...r[3].value]);
      setSnap((s) => ({
        hybrid: ok(r[0]) ?? s.hybrid,
        hybridTxs: ok(r[1]) ?? s.hybridTxs,
        classical: ok(r[2]) ?? s.classical,
        classicalTxs: ok(r[3]) ?? s.classicalTxs,
        tip: ok(r[4])?.height ?? s.tip,
        // The balance is what matters: offline means the hybrid account could not be read.
        error: r[0].status === "rejected" ? (failed?.reason instanceof Error ? failed.reason.message : "unreachable") : null,
        updatedAt: r[0].status === "fulfilled" ? Date.now() : s.updatedAt,
      }));
    };
    reload.current = () => void load();
    void load();
    const timer = setInterval(() => void load(), ms);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [h, c, base, ms]);

  const value = useMemo<Chain>(() => {
    const txs = snap.hybridTxs && snap.classicalTxs ? mergeActivity<TxLike>(snap.hybridTxs, snap.classicalTxs) as Tx[] : null;
    return { ...snap, txs, refresh: () => reload.current() };
  }, [snap]);
  return <ChainCtx.Provider value={value}>{children}</ChainCtx.Provider>;
}

/** Whether the classical address holds anything or ever sent: the line about it shows only then. */
export const classicalUsed = (chain: Chain) => chain.classical !== null && (chain.classical.balance > 0 || chain.classical.nonce > 0);

/** Runs `load` now and every `ms`; keeps the last good value when a call fails. */
export function usePoll<T>(load: () => Promise<T>, ms: number) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const tick = () =>
      load()
        .then((d) => live && (setData(d), setError(null)))
        .catch((e: unknown) => live && setError(e instanceof Error ? e.message : String(e)));
    void tick();
    const t = setInterval(tick, ms);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [load, ms]);
  return { data, error };
}
