"use client";
// The figures under the hero: read from the chain the page holds, counted up on first view and rolled to
// each new block. With no live block they are unknown, and the strip says plainly that it is a replay.
import type { BlockLite } from "@/lib/blocks";
import { distinctWinners, figure, paidShares } from "@/lib/scene";
import { REPLAY_LABEL, REPLAY_NOTE } from "@/lib/recorded";

import { useFeed } from "./ChainFeed";
import { Tick } from "./Tick";

/** What the server read before the page reached the browser; the live feed takes over from the first answer it hands to the feed. */
export function HeroFigures({ tableCount, tablesLabel, initial }: { tableCount: number | null; tablesLabel: string; initial: BlockLite[] | null }) {
  const feed = useFeed();
  const { link } = feed;
  const settled = feed.source !== "pending";
  // initial === null: the server has not answered yet (the page shows this strip as a placeholder).
  const asking = !settled && initial === null;
  const blocks = settled ? feed.blocks : (initial ?? []);
  const live = (settled ? feed.source === "live" : blocks.length > 0) && blocks.length > 0;
  const height = live ? blocks[0]!.height : null;
  const n = live ? blocks.length : null;
  const shares = live ? paidShares(blocks) : null;
  const winners = live ? distinctWinners(blocks) : null;
  const span = asking ? null : n === null ? "the live chain is not reachable" : `in the last ${figure(n)} blocks`;
  return (
    <div className="hero-strip">
      <p className="hero-status" role="status">
        {asking ? (
          <span>Public testnet</span>
        ) : live ? (
          <>
            <span className="live-dot" aria-hidden="true" />
            <span>{link === "live" ? "Live" : "Latest known state"}</span>
            <span className="hero-status-sep" aria-hidden="true">·</span>
            <span>Public testnet</span>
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
          </dd>
        </div>
        <div>
          <dt>{tablesLabel}</dt>
          <dd>
            <Tick value={tableCount} className="fig" />
          </dd>
        </div>
        <div>
          <dt>Paid shares</dt>
          <dd>
            <Tick value={shares} className="fig" />
            {span ? <span className="fig-note">{span}</span> : null}
          </dd>
        </div>
        <div>
          <dt>Different block winners</dt>
          <dd>
            <Tick value={winners} className="fig" />
            {span ? <span className="fig-note">{span}</span> : null}
          </dd>
        </div>
      </dl>
    </div>
  );
}
