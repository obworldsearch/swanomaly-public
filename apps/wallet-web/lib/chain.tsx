"use client";
// One poll of the chain for the whole unlocked wallet: both accounts, their histories and the tip. Every screen reads the
// same snapshot, so the balance, the activity and the confirmation of a payment never disagree. A failed poll keeps the last
// values and says so; a value that was never read stays null (it is never shown as zero).
import { type ReactNode, createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";

import { type TxLike, mergeActivity } from "@swanomaly/wallet";

import { type Account, type Tx, account, history, status } from "./api.ts";
import type { Session } from "../components/Wallet.tsx";

export interface Chain {
  hybrid: Account | null;
  classical: Account | null;
  hybridTxs: Tx[] | null;
  classicalTxs: Tx[] | null;
  /** Both histories merged, newest first; null until both were read. */
  txs: Tx[] | null;
  tip: number | null;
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
  return /unreachable|failed to fetch|networkerror|load failed/i.test(message) ? "The wallet cannot reach the network." : "The network answered with an error.";
}

export function ChainProvider({ session, children, ms = 4_000 }: { session: Session; children: ReactNode; ms?: number }) {
  const [snap, setSnap] = useState<Omit<Chain, "refresh" | "txs">>({
    hybrid: null,
    classical: null,
    hybridTxs: null,
    classicalTxs: null,
    tip: null,
    error: null,
    updatedAt: null,
  });
  const reload = useRef<() => void>(() => {});
  const h = session.accounts.hybrid.address;
  const c = session.accounts.classical.address;

  useEffect(() => {
    let live = true;
    const load = async () => {
      const r = await Promise.allSettled([account(h), history(h), account(c), history(c), status()]);
      if (!live) return;
      const ok = <T,>(x: PromiseSettledResult<T>) => (x.status === "fulfilled" ? x.value : undefined);
      const failed = r.find((x): x is PromiseRejectedResult => x.status === "rejected");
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
