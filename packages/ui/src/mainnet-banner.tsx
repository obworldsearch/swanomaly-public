"use client";
// The launch banner. The server renders the state of the moment; the page then asks its own server again, at the closing time and every
// half minute, so an open tab changes by itself and the banner leaves once the mainnet works. The visitor's clock is never used.
import { useEffect, useState, type ReactNode } from "react";

import { MAINNET_BANNER, STATE_PATH, type MainnetState } from "./phase.ts";

export function MainnetBanner({ initial, action }: { initial: MainnetState; /** A link shown while linking is open. */ action?: ReactNode }) {
  const [state, setState] = useState(initial);
  const { live, linking, closesInMs } = state;

  useEffect(() => {
    if (live) return;
    let gone = false;
    const read = async () => {
      try {
        const r = await fetch(STATE_PATH, { cache: "no-store" });
        const next = r.ok ? ((await r.json()) as MainnetState) : null;
        if (!gone && typeof next?.live === "boolean" && typeof next.linking === "boolean") setState(next);
      } catch {
        // The last known state stays.
      }
    };
    const every = setInterval(read, 30_000);
    const atClose = closesInMs === null ? undefined : setTimeout(read, Math.min(closesInMs + 250, 2_000_000_000));
    const shown = () => {
      if (document.visibilityState === "visible") void read();
    };
    document.addEventListener("visibilitychange", shown);
    window.addEventListener("pageshow", shown);
    return () => {
      gone = true;
      clearInterval(every);
      clearTimeout(atClose);
      document.removeEventListener("visibilitychange", shown);
      window.removeEventListener("pageshow", shown);
    };
  }, [live, linking, closesInMs]);

  if (live) return null;
  const lines = linking ? MAINNET_BANNER.linking : MAINNET_BANNER.closed;
  return (
    <aside className="swn-launch" aria-label="Mainnet launch" data-linking={linking}>
      <div className="swn-launch__inner">
        <p className="swn-launch__title">
          <span aria-hidden="true">🦢</span> {MAINNET_BANNER.title}
        </p>
        <div className="swn-launch__text">
          <p>{lines[0]}</p>
          <p className="swn-launch__more">
            {lines[1]}
            {linking && action ? <> {action}</> : null}
          </p>
        </div>
      </div>
    </aside>
  );
}
