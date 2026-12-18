"use client";
// The home page's one connection to the chain. It holds the blocks the page knows, tells the scene about
// each new one, and keeps quiet when the network cannot be reached: the connection retries with a growing
// pause, and until a real block arrives the page plays a labelled replay of recorded blocks.
// Nothing here invents a figure: with no live block, every live figure is unknown.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { createClient, parseStreamMessage, type Block } from "@swanomaly/sdk";

import { type BlockLite, lite } from "@/lib/blocks";
import { RECORDED_BLOCKS, replayTimeline } from "@/lib/recorded";

/** pending: the server has not said yet what the chain holds. */
export type Source = "pending" | "live" | "replay";
export type LinkState = "live" | "polling" | "connecting" | "offline";

/** What the scene needs to know about one block. */
export interface Arrival {
  height: number;
  tableId: number;
  rarityBits: number | null;
  /** True for a recorded block of the replay, false for a block of the chain. */
  recorded: boolean;
  /** The replay started over: clear the chain before this block. */
  restart?: boolean;
}

interface Feed {
  blocks: BlockLite[];
  source: Source;
  link: LinkState;
  /** The blocks the scene starts from, newest first; null until the server's first answer reaches the page. */
  seed: Arrival[] | null;
  /** The server's first answer: the blocks it read (none when the chain was unreachable). Only the first call counts. */
  seedInitial: (blocks: BlockLite[]) => void;
  subscribe: (listener: (a: Arrival) => void) => () => void;
}

const FeedContext = createContext<Feed | null>(null);

export function useFeed(): Feed {
  const f = useContext(FeedContext);
  if (!f) throw new Error("useFeed outside ChainFeed");
  return f;
}

const KEEP = 100;
const FIRST_REPLAY = 6;

const toArrival = (b: BlockLite): Arrival => ({ height: b.height, tableId: b.table_id, rarityBits: Number.parseFloat(b.rarity_bits) || null, recorded: false });

const replaySeed = (): Arrival[] =>
  replayTimeline(RECORDED_BLOCKS)
    .slice(0, FIRST_REPLAY)
    .map((s) => ({ height: s.height, tableId: s.tableId, rarityBits: s.rarityBits, recorded: true }))
    .reverse();

export function ChainFeed({ apiBase, children }: { apiBase: string; children: ReactNode }) {
  const [blocks, setBlocks] = useState<BlockLite[]>([]);
  const [link, setLink] = useState<LinkState>("connecting");
  const listeners = useRef(new Set<(a: Arrival) => void>());
  const last = useRef(-1);
  const hasLive = useRef(false);
  const seeded = useRef(false);
  const [source, setSource] = useState<Source>("pending");
  const [seed, setSeed] = useState<Arrival[] | null>(null);

  const seedInitial = useCallback((list: BlockLite[]) => {
    if (seeded.current) return;
    seeded.current = true;
    if (list.length > 0) {
      hasLive.current = true;
      last.current = Math.max(last.current, list[0]!.height);
      setSource("live");
      setBlocks((cur) => {
        const known = new Set(list.map((b) => b.height));
        return [...cur.filter((b) => !known.has(b.height)), ...list].sort((a, b) => b.height - a.height).slice(0, KEEP);
      });
      setSeed(list.slice(0, 40).map(toArrival));
    } else {
      setSeed(replaySeed());
      if (!hasLive.current) setSource("replay");
    }
  }, []);

  const emit = (a: Arrival) => listeners.current.forEach((l) => l(a));

  // The live connection: WebSocket from the last height we hold, then polling with a growing pause.
  useEffect(() => {
    const client = createClient({ baseUrl: apiBase });
    let socket: WebSocket | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let closed = false;
    let failures = 0;
    const add = (full: Block) => {
      const b = lite(full);
      if (b.height <= last.current) return;
      last.current = b.height;
      if (!hasLive.current) {
        hasLive.current = true;
        setSource("live");
      }
      setBlocks((list) => [b, ...list.filter((x) => x.height < b.height)].slice(0, KEEP));
      emit(toArrival(b));
    };
    const later = (ms: number, fn: () => void) => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(fn, ms);
    };
    const pause = () => Math.min(60_000, 5_000 * 2 ** Math.min(failures, 4));
    const poll = async () => {
      if (closed) return;
      try {
        const fresh = await client.blocks({ limit: 20 });
        failures = 0;
        setLink("polling");
        if (!hasLive.current && fresh.length > 0) {
          // First contact after an unreachable start: take the whole list as the chain, without light.
          hasLive.current = true;
          last.current = fresh[0]!.height;
          setSource("live");
          setBlocks(fresh.map(lite));
        } else {
          fresh.filter((b) => b.height > last.current).reverse().forEach(add);
        }
      } catch {
        failures += 1;
        setLink("offline");
      }
      later(pause(), connect);
    };
    const connect = () => {
      if (closed) return;
      try {
        socket = new WebSocket(client.streamUrl(last.current >= 0 ? last.current + 1 : undefined));
      } catch {
        void poll();
        return;
      }
      let opened = false;
      socket.onopen = () => {
        opened = true;
        failures = 0;
        setLink("live");
        if (timer) clearTimeout(timer);
      };
      socket.onmessage = (e) => {
        const m = parseStreamMessage(String(e.data));
        if (m.kind === "block") add(m.block);
        else {
          setBlocks((list) => list.filter((b) => b.height <= m.height));
          last.current = Math.min(last.current, m.height);
        }
      };
      socket.onclose = () => {
        if (closed) return;
        if (!opened) failures += 1;
        setLink(opened ? "connecting" : "offline");
        later(pause(), () => void poll());
      };
    };
    // Start after the first paint: the page does not wait for the chain.
    later(600, connect);
    return () => {
      closed = true;
      if (timer) clearTimeout(timer);
      socket?.close();
    };
  }, [apiBase]);

  // The replay: only while no live block is known. It stops for good at the first real block.
  useEffect(() => {
    if (source !== "replay") return;
    const steps = replayTimeline(RECORDED_BLOCKS);
    let timer: ReturnType<typeof setTimeout> | null = null;
    let i = FIRST_REPLAY;
    const next = () => {
      if (hasLive.current) return;
      const step = steps[i];
      if (!step) {
        // Played to the end: start over after a pause, with the chain cleared.
        i = FIRST_REPLAY;
        timer = setTimeout(() => {
          const first = steps[FIRST_REPLAY - 1]!;
          emit({ height: first.height, tableId: first.tableId, rarityBits: first.rarityBits, recorded: true, restart: true });
          timer = setTimeout(next, 3000);
        }, 5000);
        return;
      }
      emit({ height: step.height, tableId: step.tableId, rarityBits: step.rarityBits, recorded: true });
      i += 1;
      const upcoming = steps[i];
      timer = setTimeout(next, upcoming ? Math.max(1200, upcoming.at - step.at) : 1200);
    };
    timer = setTimeout(next, 3200);
    return () => {
      if (timer) clearTimeout(timer);
    };
  }, [source]);

  const value = useMemo<Feed>(
    () => ({
      blocks,
      source,
      link,
      seed,
      seedInitial,
      subscribe: (listener) => {
        listeners.current.add(listener);
        return () => {
          listeners.current.delete(listener);
        };
      },
    }),
    [blocks, source, link, seed, seedInitial],
  );
  return <FeedContext.Provider value={value}>{children}</FeedContext.Provider>;
}

/** Rendered by the server once it knows what the chain holds: hands that first answer to the feed. It draws nothing. */
export function FeedSeed({ blocks }: { blocks: BlockLite[] }) {
  const { seedInitial } = useFeed();
  useEffect(() => {
    seedInitial(blocks);
  }, [blocks, seedInitial]);
  return null;
}
