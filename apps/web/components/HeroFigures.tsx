"use client";
// The figures under the hero: read from the chain the page holds, counted up on first view and rolled to each new block. Four live figures:
// the chain height, the addresses the network has seen, the tables in play, and the blocks left before the next AI window closes. With no
// live block they are unknown, and the strip says plainly that it is a replay. The address count is read again from the public API every minute.
import { useEffect, useState } from "react";

import { createClient } from "@swanomaly/sdk";

import type { BlockLite } from "@/lib/blocks";
import { scoringClock } from "@/lib/ai";
import { REPLAY_LABEL, REPLAY_NOTE } from "@/lib/recorded";

import { useFeed } from "./ChainFeed";
import { Tick } from "./Tick";

export interface HeroFacts {
  /** The network the API reports ("Mainnet", "Public testnet"...), or null when it does not say. */
  networkName: string | null;
  addressesSeen: number | null;
  /** First height that scores, and the window length, as the API gives them. Null when unknown. */
  firstScored: number | null;
  windowBlocks: number | null;
}

/** The addresses seen: the server's reading, then the API's answer every minute. A failed read keeps the last good figure. */
function useAddressesSeen(initial: number | null, apiBase: string): number | null {
  const [seen, setSeen] = useState(initial);
  useEffect(() => {
    const client = createClient({ baseUrl: apiBase });
    let stop = false;
    const read = () =>
      client
        .network()
        .then((n) => {
          if (!stop) setSeen(n.addresses_seen);
        })
        .catch(() => undefined);
    const id = setInterval(read, 60_000);
    return () => {
      stop = true;
      clearInterval(id);
    };
  }, [apiBase]);
  return seen;
}

/** What the server read before the page reached the browser; the live feed takes over from the first answer it hands to the feed. */
export function HeroFigures({ tableCount, tablesLabel, initial, facts, apiBase }: { tableCount: number | null; tablesLabel: string; initial: BlockLite[] | null; facts: HeroFacts; apiBase: string }) {
  const feed = useFeed();
  const { link } = feed;
  const settled = feed.source !== "pending";
  // initial === null: the server has not answered yet (the page shows this strip as a placeholder).
  const asking = !settled && initial === null;
  const blocks = settled ? feed.blocks : (initial ?? []);
  const live = (settled ? feed.source === "live" : blocks.length > 0) && blocks.length > 0;
  const height = live ? blocks[0]!.height : null;
  const addresses = useAddressesSeen(facts.addressesSeen, apiBase);
  const clock = height !== null && facts.firstScored !== null && facts.windowBlocks !== null ? scoringClock(height, facts.firstScored, facts.windowBlocks) : null;
  const name = facts.networkName;
  return (
    <div className="hero-strip">
      <p className="hero-status" role="status">
        {asking ? (
          <span>{name ?? "Reading the network"}</span>
        ) : live ? (
          <>
            <span className="live-dot" aria-hidden="true" />
            <span>{link === "live" ? "Live" : "Latest known state"}</span>
            {name ? (
              <>
                <span className="hero-status-sep" aria-hidden="true">
                  ·
                </span>
                <span>{name}</span>
              </>
            ) : null}
          </>
        ) : (
          <>
            <span className="hero-replay-mark" aria-hidden="true" />
            <strong>{REPLAY_LABEL}</strong>
            <span className="hero-status-note">{REPLAY_NOTE}</span>
          </>
        )}
      </p>
      <dl className="hero-figures">
        <div>
          <dt>Chain height</dt>
          <dd>
            <Tick value={height} className="fig" />
            <span className="fig-note">blocks since the genesis</span>
          </dd>
        </div>
        <div>
          <dt>Addresses seen</dt>
          <dd>
            <Tick value={live ? addresses : null} className="fig" />
            <span className="fig-note">on the chain so far</span>
          </dd>
        </div>
        <div>
          <dt>{tablesLabel}</dt>
          <dd>
            <Tick value={tableCount} className="fig" />
            <span className="fig-note">one drawn for every block</span>
          </dd>
        </div>
        <div>
          <dt>Next AI window closes in</dt>
          <dd>
            <Tick value={live && clock ? clock.blocksToNext : null} className="fig" />
            <span className="fig-note">{live && clock ? `blocks · ${clock.closed.toLocaleString("en-US")} closed so far` : "read from the chain"}</span>
          </dd>
        </div>
      </dl>
    </div>
  );
}
