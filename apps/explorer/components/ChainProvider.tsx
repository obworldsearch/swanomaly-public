"use client";
// The explorer's one connection to the chain. It holds the latest blocks, keeps them current (WebSocket from the last
// known height, polling when the socket is not there, a retry with a growing pause when nothing answers) and tells
// every page how fresh that is. Nothing is invented: with no block the tip is unknown, not 0.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { type Block, createClient, parseStreamMessage } from "@swanomaly/sdk";

import { type ChainBlock, lite } from "@/lib/chain";

export type { ChainBlock };

/** connecting: nothing heard yet. live: the socket is open. polling: the socket is down, the list is still refreshed. offline: nothing answers. */
export type Link = "connecting" | "live" | "polling" | "offline";

interface Chain {
  /** Newest first. */
  blocks: ChainBlock[];
  /** The newest height known, or null when no block is known. */
  tip: number | null;
  link: Link;
  /** Hands the page's first answer from the server to the feed (blocks newest first). */
  seed: (blocks: ChainBlock[]) => void;
}

const ChainContext = createContext<Chain | null>(null);

export function useChain(): Chain {
  const c = useContext(ChainContext);
  if (!c) throw new Error("useChain outside ChainProvider");
  return c;
}

const KEEP = 100;
const merge = (a: ChainBlock[], b: ChainBlock[]) => {
  const byHeight = new Map<number, ChainBlock>();
  for (const x of [...a, ...b]) byHeight.set(x.height, x);
  return [...byHeight.values()].sort((x, y) => y.height - x.height).slice(0, KEEP);
};

export function ChainProvider({ apiBase, children }: { apiBase: string; children: ReactNode }) {
  const [blocks, setBlocks] = useState<ChainBlock[]>([]);
  const [link, setLink] = useState<Link>("connecting");
  const last = useRef(-1);
  const seeded = useRef(false);
  const failures = useRef(0);

  const seed = useCallback((list: ChainBlock[]) => {
    if (list.length === 0) return;
    seeded.current = true;
    last.current = Math.max(last.current, list[0]!.height);
    setBlocks((cur) => merge(cur, list));
  }, []);

  useEffect(() => {
    const client = createClient({ baseUrl: apiBase });
    let socket: WebSocket | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let closed = false;
    const later = (ms: number, fn: () => void) => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(fn, ms);
    };
    const add = (b: Block) => {
      if (b.height <= last.current) return;
      last.current = b.height;
      setBlocks((cur) => merge(cur, [lite(b)]));
    };
    const pause = () => Math.min(60_000, 5_000 * 2 ** Math.min(failures.current, 4));
    const poll = async () => {
      if (closed) return;
      try {
        const fresh = await client.blocks({ limit: seeded.current ? 20 : 30 });
        failures.current = 0;
        if (fresh.length > 0) {
          seeded.current = true;
          last.current = Math.max(last.current, fresh[0]!.height);
          setBlocks((cur) => merge(cur, fresh.map(lite)));
        }
        setLink((l) => (l === "live" ? l : "polling"));
        later(10_000, connect);
      } catch {
        failures.current += 1;
        setLink("offline");
        later(pause(), connect);
      }
    };
    const connect = () => {
      if (closed) return;
      if (typeof navigator !== "undefined" && navigator.onLine === false) {
        setLink("offline");
        later(5_000, connect);
        return;
      }
      try {
        socket = new WebSocket(client.streamUrl(last.current >= 0 ? last.current + 1 : undefined));
      } catch {
        void poll();
        return;
      }
      let opened = false;
      socket.onopen = () => {
        opened = true;
        failures.current = 0;
        setLink("live");
        if (timer) clearTimeout(timer);
      };
      socket.onmessage = (e) => {
        try {
          const m = parseStreamMessage(String(e.data));
          if (m.kind === "block") add(m.block);
          else {
            setBlocks((cur) => cur.filter((b) => b.height <= m.height));
            last.current = Math.min(last.current, m.height);
          }
        } catch {
          // a message that does not parse is ignored; the list keeps its last good state
        }
      };
      socket.onclose = () => {
        if (closed) return;
        if (!opened) failures.current += 1;
        setLink("connecting");
        later(opened ? 1_000 : 0, () => void poll());
      };
    };
    // After the first paint and a short pause: the page does not wait for the chain.
    const idle = (window as Window & { requestIdleCallback?: (f: () => void, o?: { timeout: number }) => number }).requestIdleCallback;
    const loadFirst = async () => {
      try {
        const fresh = await client.blocks({ limit: 30 });
        if (fresh.length > 0) {
          seeded.current = true;
          last.current = Math.max(last.current, fresh[0]!.height);
          setBlocks((cur) => merge(cur, fresh.map(lite)));
        }
      } catch {
        failures.current += 1;
      }
    };
    const start = () => void (seeded.current ? Promise.resolve() : loadFirst()).then(() => !closed && connect());
    if (idle) idle(start, { timeout: 1500 });
    else later(600, start);
    const online = () => later(0, connect);
    const offline = () => setLink("offline");
    window.addEventListener("online", online);
    window.addEventListener("offline", offline);
    return () => {
      closed = true;
      if (timer) clearTimeout(timer);
      socket?.close();
      window.removeEventListener("online", online);
      window.removeEventListener("offline", offline);
    };
  }, [apiBase]);

  const value = useMemo<Chain>(() => ({ blocks, tip: blocks[0]?.height ?? null, link, seed }), [blocks, link, seed]);
  return <ChainContext.Provider value={value}>{children}</ChainContext.Provider>;
}

/** Rendered by a server page once it knows what the chain holds: hands that first answer to the feed. It draws nothing. */
export function ChainSeed({ blocks }: { blocks: ChainBlock[] }) {
  const { seed } = useChain();
  useEffect(() => {
    seed(blocks);
  }, [blocks, seed]);
  return null;
}
