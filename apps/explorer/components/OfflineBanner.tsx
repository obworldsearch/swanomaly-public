"use client";
// The one notice about the connection: shown only while the browser is offline or no answer has come for a while, never
// at the start. It says what the figures on the page are (the last known state), not that something is broken.
import { Banner } from "@swanomaly/ui/components";

import { useChain } from "./ChainProvider";

export function OfflineBanner({ waiting }: { waiting: boolean }) {
  const { link, tip } = useChain();
  // Before the mainnet works, a silent chain is expected and the banner says so: only a browser that is itself offline is told.
  if (link !== "offline" || (waiting && navigator.onLine)) return null;
  return (
    <div className="ex-offline">
      <Banner tone="warning" title="You are offline, or the chain does not answer">
        {tip === null ? "Figures stay unknown until a block arrives." : "Figures show the last known state and update again as soon as the connection returns."}
      </Banner>
    </div>
  );
}
