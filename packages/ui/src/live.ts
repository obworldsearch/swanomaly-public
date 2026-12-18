"use client";
// Live blocks (§17.2): WebSocket from the public API, resuming from the last seen height after a
// disconnect, with polling every 10 s as the fallback. Shared by the website, explorer and wallet.
import { useEffect, useRef, useState } from "react";

import { type Block, createClient, parseStreamMessage } from "@swanomaly/sdk";

export type LiveState = "live" | "polling" | "connecting";

export function useLiveBlocks(initial: Block[], apiBase: string, keep = 20): { blocks: Block[]; state: LiveState } {
  const [blocks, setBlocks] = useState<Block[]>(initial);
  const [state, setState] = useState<LiveState>("connecting");
  const last = useRef<number>(initial[0]?.height ?? 0);

  useEffect(() => {
    const client = createClient({ baseUrl: apiBase });
    let socket: WebSocket | null = null;
    let poll: ReturnType<typeof setInterval> | null = null;
    let retry: ReturnType<typeof setTimeout> | null = null;
    let closed = false;
    const add = (b: Block) => {
      last.current = Math.max(last.current, b.height);
      setBlocks((list) => [b, ...list.filter((x) => x.height < b.height)].slice(0, keep));
    };
    const startPolling = () => {
      setState("polling");
      if (poll) return;
      poll = setInterval(async () => {
        try {
          const fresh = await client.blocks({ limit: Math.min(keep, 100) });
          fresh.filter((b) => b.height > last.current).reverse().forEach(add);
        } catch {
          // keep the last known list
        }
      }, 10_000);
    };
    const connect = () => {
      if (closed) return;
      try {
        socket = new WebSocket(client.streamUrl(last.current + 1));
      } catch {
        startPolling();
        return;
      }
      socket.onopen = () => {
        setState("live");
        if (poll) {
          clearInterval(poll);
          poll = null;
        }
      };
      socket.onmessage = (e) => {
        const m = parseStreamMessage(String(e.data));
        if (m.kind === "block") add(m.block);
        else setBlocks((list) => list.filter((b) => b.height <= m.height));
      };
      socket.onclose = () => {
        if (closed) return;
        startPolling();
        retry = setTimeout(connect, 5_000);
      };
    };
    connect();
    return () => {
      closed = true;
      socket?.close();
      if (poll) clearInterval(poll);
      if (retry) clearTimeout(retry);
    };
  }, [apiBase, keep]);

  return { blocks, state };
}

/** Seconds since the epoch, ticking every `ms`, known only after hydration (the server's clock differs). */
export function useNow(ms = 5_000): number | null {
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    setNow(Date.now() / 1000);
    const t = setInterval(() => setNow(Date.now() / 1000), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}
