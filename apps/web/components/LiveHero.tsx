"use client";
// The living part of the hero (§16.7, §17.2): every new block stamps its seal, The Draw settles on
// its table, and the figures roll to their new values.
import { FAMILIES, ago } from "@swanomaly/ui";
import { DrawWheel, SealStamp, WaxChip, useLiveBlocks, useNow, useTween } from "@swanomaly/ui/react";
import type { Block } from "@swanomaly/sdk";

export function LiveSeal({ initial, apiBase }: { initial: Block[]; apiBase: string }) {
  const { blocks, state } = useLiveBlocks(initial, apiBase, 1);
  const b = blocks[0];
  const now = useNow();
  const height = useTween(b?.height ?? 0);
  if (!b) return <div role="status" className="skeleton aspect-square w-full" aria-label="The latest block appears when the chain is reachable" />;
  const family = FAMILIES[Math.floor(b.table_id / 1000) - 1];
  return (
    <figure className="flex flex-col items-center gap-16">
      <div className="w-full max-w-[440px]">
        <SealStamp hash={b.hash} height={b.height} tableId={b.table_id} size={440} />
      </div>
      <figcaption className="flex flex-col items-center gap-8 text-center">
        <span className="engraved text-14 text-text-secondary">Latest block</span>
        <span className="font-display text-36 tabular" aria-live="polite">
          {height.toLocaleString("en-US")}
        </span>
        <span className="flex flex-wrap items-center justify-center gap-8 text-14 text-text-secondary">
          <WaxChip tone={state === "live" ? "live" : "neutral"}>{state === "live" ? "Live" : state === "polling" ? "Updating" : "Connecting"}</WaxChip>
          {family ? <span>{family.name}</span> : null}
          <span>{now === null ? "" : ago(b.timestamp, now)}</span>
        </span>
      </figcaption>
    </figure>
  );
}

export function LiveDraw({ initial, apiBase }: { initial: Block[]; apiBase: string }) {
  const { blocks } = useLiveBlocks(initial, apiBase, 1);
  const b = blocks[0];
  if (!b) return null;
  return <DrawWheel tableId={b.table_id} height={b.height} />;
}
