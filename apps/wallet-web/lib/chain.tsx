"use client";
// One poll of the chain for the whole unlocked wallet: both accounts, their histories and the tip. Every screen reads the
// same snapshot, so the balance, the activity and the confirmation of a payment never disagree. A failed poll keeps the last
// values and says so; a value that was never read stays null (it is never shown as zero).
import { type ReactNode, createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";

import { type EarningRow, earningRows } from "@swanomaly/ui";
import { type TxLike, dueForRebroadcast, mergeActivity, otherNetworkMessage, stillPending } from "@swanomaly/wallet";

import { type Account, type Tx, account, broadcast, history, rewards, status } from "./api.ts";
import { outbox } from "./outbox.ts";
import type { Session } from "../components/Wallet.tsx";

export interface Chain {
  hybrid: Account | null;
  classical: Account | null;
  hybridTxs: Tx[] | null;
  classicalTxs: Tx[] | null;
  /** Both histories merged, newest first; null until both were read. */
  txs: Tx[] | null;
  tip: number | null;
  /** Mining rewards of both accounts, newest first; null until read. They are not transactions, so no history lists them. */
  earnings: EarningRow[] | null;
  /** The reason of the last failed poll, in plain words; null when the last poll worked. */
  error: string | null;
  /** When the balance was last read (ms since the epoch); null if never. */
  updatedAt: number | null;
  refresh: () => void;
}

const Ctx = createContext<Chain | null>(null);

export const useChain = (): Chain => {
  const c = useContext(Ctx);
  if (!c) throw new Error("useChain outside ChainProvider");
  return c;
};

/** The words for a failed request: what happened and nothing raw. */
export function friendly(message: string | null): string {
  if (message === null) return "";
  const other = otherNetworkMessage(message);
  if (other) return other;
  return /unreachable|failed to fetch|networkerror|load failed/i.test(message) ? "The wallet cannot reach the network." : "The network answered with an error.";
}

export function ChainProvider({ session, children, ms = 4_000 }: { session: Session; children: ReactNode; ms?: number }) {
  const [snap, setSnap] = useState<Omit<Chain, "refresh" | "txs">>({
    hybrid: null,
    classical: null,
    hybridTxs: null,
    classicalTxs: null,
    tip: null,
    earnings: null,
    error: null,
    updatedAt: null,
  });
  const reload = useRef<() => void>(() => {});
  const h = session.accounts.hybrid.address;
  const c = session.accounts.classical.address;

  useEffect(() => {
    let live = true;
    let polls = 0;
    const lastSent = new Map<string, number>();
    // A node forgets waiting payments when it restarts: hand the ones still not in a block to the network again.
    const resend = (chainTxs: readonly { id: string }[]) => {
      const now = Date.now();
      for (const e of dueForRebroadcast(stillPending(outbox.all(), chainTxs), lastSent, now)) {
        lastSent.set(e.id, now);
        void broadcast(e.raw!).catch(() => {}); // Already waiting, or already in a block: both answers are fine.
      }
    };
    // Rewards arrive with blocks, so they are read less often than balances.
    const loadEarnings = async () => {
      const r = await Promise.allSettled([rewards(h), rewards(c)]);
      if (!live || r[0].status !== "fulfilled" || r[1].status !== "fulfilled") return;
      const rows = [...earningRows(r[0].value), ...earningRows(r[1].value)].sort((a, b) => b.height - a.height);
      setSnap((s) => ({ ...s, earnings: rows }));
    };
    const load = async () => {
      if (polls++ % 5 === 0) void loadEarnings();
      const r = await Promise.allSettled([account(h), history(h), account(c), history(c), status()]);
      if (!live) return;
      const ok = <T,>(x: PromiseSettledResult<T>) => (x.status === "fulfilled" ? x.value : undefined);
      const failed = r.find((x): x is PromiseRejectedResult => x.status === "rejected");
      const listed = [...(ok(r[1]) ?? []), ...(ok(r[3]) ?? [])];
      if (r[1].status === "fulfilled" && r[3].status === "fulfilled") resend(listed);
      setSnap((s) => ({
        ...s,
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
    const timer = window.setInterval(() => void load(), ms);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [h, c, ms]);

  const refresh = useCallback(() => reload.current(), []);
  const value = useMemo<Chain>(
    () => ({
      ...snap,
      txs: snap.hybridTxs && snap.classicalTxs ? mergeActivity<TxLike & Tx>(snap.hybridTxs, snap.classicalTxs) : null,
      refresh,
    }),
    [snap, refresh],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

/** Whether the classical account holds funds or has been used: then the wallet shows it. */
export const classicalUsed = (a: Account | null) => a !== null && (a.balance > 0 || a.nonce > 0);
