"use client";
// Small watchers of the live data: what just arrived, which rows are new, and a counter that ticks when a block arrives.
import { useEffect, useRef, useState } from "react";

import { receivedSince } from "@swanomaly/ui/wallet";

/** The amount that arrived between two reads of a balance, kept for `ms` so the person sees it; `null` otherwise. */
export function useReceived(balance: number | null, key: string, ms = 9_000): number | null {
  const [seen, setSeen] = useState<number | null>(null);
  const last = useRef<{ key: string; balance: number | null }>({ key, balance: null });
  useEffect(() => {
    const before = last.current.key === key ? last.current.balance : null;
    last.current = { key, balance };
    const got = receivedSince(before, balance);
    if (got === null) return;
    setSeen(got);
    const t = window.setTimeout(() => setSeen(null), ms);
    return () => window.clearTimeout(t);
  }, [balance, key, ms]);
  return seen;
}

/** The ids that appeared after the list first loaded: they get a short highlight. The first load highlights nothing. */
export function useNewIds(ids: readonly string[] | null, ms = 6_000): ReadonlySet<string> {
  const known = useRef<Set<string> | null>(null);
  const [fresh, setFresh] = useState<ReadonlySet<string>>(new Set());
  const joined = ids?.join(",") ?? null;
  useEffect(() => {
    if (ids === null) return;
    if (known.current === null) {
      known.current = new Set(ids);
      return;
    }
    const added = ids.filter((id) => !known.current!.has(id));
    for (const id of added) known.current.add(id);
    if (added.length === 0) return;
    setFresh((f) => new Set([...f, ...added]));
    const t = window.setTimeout(() => setFresh((f) => new Set([...f].filter((id) => !added.includes(id)))), ms);
    return () => window.clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [joined, ms]);
  return fresh;
}
