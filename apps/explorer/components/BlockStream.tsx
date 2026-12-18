"use client";
// The live block stream: the latest blocks as rows, newest first. A new block slides in at the top and glows for a moment
// (the Web Animations API: transforms and opacity only, nothing that moves the page). While the visitor points at the list
// or has focus in it, the list holds still and says how many blocks are waiting. Reduced motion: rows simply change.
import Link from "next/link";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { famClass } from "@/lib/activity";
import { figure } from "@/lib/format";
import { reducedMotion, useNow } from "@/lib/now";
import { ago, clock } from "@/lib/time";

import type { ChainBlock } from "./ChainProvider";

export const STREAM_ROWS = 12;

export interface TableName {
  code: string;
  name: string;
}

export function BlockStream({ blocks, names, limit = STREAM_ROWS }: { blocks: ChainBlock[]; names: ReadonlyMap<number, TableName>; limit?: number }) {
  const now = useNow(2000);
  const list = useRef<HTMLOListElement>(null);
  const latest = useRef(blocks);
  latest.current = blocks;
  const [hover, setHover] = useState(false);
  const [focus, setFocus] = useState(false);
  const paused = hover || focus;
  const [held, setHeld] = useState<ChainBlock[] | null>(null);
  useEffect(() => {
    setHeld(paused ? (cur) => cur ?? latest.current.slice(0, limit) : null);
  }, [paused, limit]);
  const shown = paused && held ? held : blocks.slice(0, limit);
  const waiting = paused && held && blocks[0] && held[0] ? Math.max(0, blocks[0].height - held[0].height) : 0;

  const head = shown[0]?.height ?? null;
  const prev = useRef<number | null>(head);
  useLayoutEffect(() => {
    const before = prev.current;
    prev.current = head;
    if (before === null || head === null || head <= before || reducedMotion()) return;
    const ol = list.current;
    const first = ol?.firstElementChild as HTMLElement | null | undefined;
    if (!ol || !first) return;
    const rows = Math.min(3, head - before);
    const rowH = first.offsetHeight;
    ol.animate([{ transform: `translateY(${-rowH * rows}px)` }, { transform: "translateY(0)" }], { duration: 520, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
    first.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 420, delay: 160, easing: "ease-out", fill: "backwards" });
    first.animate([{ backgroundColor: "color-mix(in srgb, var(--theme-live) 26%, transparent)" }, { backgroundColor: "transparent" }], { duration: 2600, delay: 160, easing: "ease-out" });
  }, [head]);

  const label = (b: ChainBlock) => names.get(b.table_id);
  return (
    <div className="ex-stream" onPointerEnter={() => setHover(true)} onPointerLeave={() => setHover(false)} onFocus={() => setFocus(true)} onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && setFocus(false)}>
      <div className="ex-row ex-row--head" aria-hidden="true">
        <span>Block</span>
        <span>Table</span>
        <span>Time</span>
        <span>Rarity</span>
        <span>Activity</span>
      </div>
      <div className="ex-stream__clip">
        <ol ref={list} className="ex-stream__list" aria-label="Latest blocks, newest first">
          {shown.map((b) => {
            const t = label(b);
            return (
              <li key={b.height} className={`ex-row ${famClass(b.table_id)}`}>
                <Link href={`/block/${b.height}`} className="ex-row__link">
                  <span className="ex-row__h">{figure(b.height)}</span>
                  <span className="ex-row__table fchip">
                    <code>{t?.code ?? `#${b.table_id}`}</code>
                    {t ? <span className="ex-row__name">{t.name}</span> : null}
                  </span>
                  <span className="ex-row__time">{now === null ? `${clock(b.timestamp)} UTC` : ago(b.timestamp, now)}</span>
                  <span className="ex-row__bits">{b.rarity_bits} bits</span>
                  <span className="ex-row__counts">
                    {b.tx_count} tx · {b.share_count} {b.share_count === 1 ? "share" : "shares"}
                  </span>
                </Link>
              </li>
            );
          })}
        </ol>
      </div>
      <p className="ex-stream__hold" role="status" aria-live="polite" data-on={waiting > 0 || undefined}>
        {waiting > 0 ? `${waiting} new ${waiting === 1 ? "block" : "blocks"} waiting. Move the pointer away to see ${waiting === 1 ? "it" : "them"}.` : ""}
      </p>
    </div>
  );
}
