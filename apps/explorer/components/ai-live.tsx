"use client";
// The AI pages' one source of live figures. The server hands it the API's answer at render time; from then on it keeps three things
// current: the API's snapshot (read again every 20 s and right after a window closes), the closed windows the API recorded, and the
// blocks the chain feed already streams. A training step is a block won on a table, so a block that arrives raises that table's step
// count at once, without waiting for the next read. Nothing is guessed: a figure the API did not give stays unknown.
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { createClient, type Ai, type AiModel } from "@swanomaly/sdk";
import { fetchAiHistory, type AiHistory } from "@swanomaly/sdk/ai-history";

import { feedRows, liveSteps, networkKind, tipOf, windowClock, type Clock, type FeedRow, type NetworkKind } from "@/lib/ai";
import type { TableLite } from "@/lib/chain";

import "./ai.css";
import { useChain, type ChainBlock, type Link } from "./ChainProvider";

export interface AiLive {
  /** The API's latest snapshot; null when it could not be read. */
  ai: Ai | null;
  history: AiHistory | null;
  /** The registry, by table id. */
  tables: ReadonlyMap<number, TableLite & { weight?: number }>;
  net: NetworkKind | null;
  /** The newest height known (snapshot or stream). */
  tip: number | null;
  clock: Clock | null;
  /** Models in the order of their table codes. Never ordered by score. */
  models: AiModel[];
  /** The training steps of a table's model now. */
  steps: (tableId: number) => number | null;
  /** The latest blocks as training steps, newest first. */
  feed: FeedRow[];
  blocks: ChainBlock[];
  link: Link;
  /** True for a few seconds after a window closes. */
  closing: boolean;
}

const Ctx = createContext<AiLive | null>(null);

export function useAiLive(): AiLive {
  const c = useContext(Ctx);
  if (!c) throw new Error("useAiLive outside AiLiveProvider");
  return c;
}

const byCode = (a: AiModel, b: AiModel) => (a.code || String(a.table_id)).localeCompare(b.code || String(b.table_id), "en", { numeric: true });

export function AiLiveProvider({
  apiBase,
  ai: first,
  history: firstHistory,
  tables,
  netChainId,
  children,
}: {
  apiBase: string;
  ai: Ai | null;
  history: AiHistory | null;
  tables: readonly (TableLite & { weight?: number })[];
  /** The node's chain id as the server read it; null when it did not say. */
  netChainId: number | null;
  children: ReactNode;
}) {
  const { blocks, link } = useChain();
  const [ai, setAi] = useState<Ai | null>(first);
  const [history, setHistory] = useState<AiHistory | null>(firstHistory);
  const [closing, setClosing] = useState(false);
  const net = useMemo(() => networkKind(netChainId === null ? null : { node: { chain_id: netChainId } }), [netChainId]);
  const registry = useMemo(() => new Map(tables.map((t) => [t.table_id, t] as const)), [tables]);

  const tip = ai ? tipOf(ai, blocks) : (blocks[0]?.height ?? null);
  const clock = tip === null ? null : windowClock(tip, ai?.window_blocks ?? 720);
  const snapshotClosed = ai ? windowClock(ai.height, ai.window_blocks).closed : null;

  // Read the API again now and then, and right after the chain crosses a window boundary.
  const client = useMemo(() => createClient({ baseUrl: apiBase }), [apiBase]);
  useEffect(() => {
    let off = false;
    const read = async () => {
      try {
        const next = await client.ai();
        if (!off) setAi(next);
      } catch {
        // keep the last good snapshot
      }
    };
    const id = setInterval(() => void read(), 20_000);
    return () => {
      off = true;
      clearInterval(id);
    };
  }, [client]);

  const closedNow = clock?.closed ?? null;
  const lastClosed = useRef<number | null>(closedNow);
  useEffect(() => {
    if (closedNow === null) return;
    const before = lastClosed.current;
    lastClosed.current = closedNow;
    if (before === null || closedNow <= before) return;
    setClosing(true);
    const timers = [
      setTimeout(() => setClosing(false), 6_000),
      ...[1_500, 6_000].map((ms) =>
        setTimeout(() => {
          void client.ai().then(setAi, () => undefined);
          void fetchAiHistory(apiBase).then((h) => h && setHistory(h));
        }, ms),
      ),
    ];
    return () => timers.forEach(clearTimeout);
  }, [closedNow, client, apiBase]);
  // A snapshot that is behind the stream by a whole window is stale: read it now.
  useEffect(() => {
    if (snapshotClosed !== null && closedNow !== null && closedNow > snapshotClosed) void client.ai().then(setAi, () => undefined);
  }, [snapshotClosed, closedNow, client]);

  const models = useMemo(() => (ai ? [...ai.models].sort(byCode) : []), [ai]);
  const steps = useMemo(() => {
    const m = new Map<number, number>();
    if (ai) for (const x of ai.models) m.set(x.table_id, liveSteps(x, ai, blocks));
    return m;
  }, [ai, blocks]);
  const feed = useMemo(() => feedRows(blocks, steps, ai?.training_start_height ?? Number.MAX_SAFE_INTEGER), [blocks, steps, ai]);

  const value = useMemo<AiLive>(
    () => ({ ai, history, tables: registry, net, tip, clock, models, steps: (id) => steps.get(id) ?? null, feed, blocks, link, closing }),
    [ai, history, registry, net, tip, clock, models, steps, feed, blocks, link, closing],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
