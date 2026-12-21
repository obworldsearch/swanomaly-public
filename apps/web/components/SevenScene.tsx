"use client";
// The hero of the home page: the seven launch tables as lights on an arch, the chain as a lane of blocks below. When a block arrives (from the
// live chain, or from the labelled replay of recorded blocks), the table that was drawn flashes, a line of light runs from it to the new block,
// and a dashed ring turns once around the table: the second job of the block, the training step of that table's model. With reduced motion, or
// before any block, the same drawing stands still and the caption says what the last block was. Everything shown is a block the page holds.
import { useEffect, useRef, useState } from "react";

import { groupOfTable } from "@/lib/scene";
import { CELL, CHAIN_KEEP, LANE_Y, SCENE_LABEL, VIEW, beamPath, cellCenter, nodeIndex, nodePositions, pushBlock, type ChainBlock, type Layout, type Pt } from "@/lib/sevenScene";

import { useFeed } from "./ChainFeed";

export interface SceneTable {
  id: number;
  code: string;
  name: string;
}

interface Last {
  height: number;
  tableId: number;
  /** True for a block that arrived after the page loaded: only these play the light. */
  fresh: boolean;
  recorded: boolean;
}

const famClass = (tableId: number) => `fam-${groupOfTable(tableId) ?? "none"}`;

function Scene({ layout, tables, pts, chain, last }: { layout: Layout; tables: readonly SceneTable[]; pts: Pt[]; chain: readonly ChainBlock[]; last: Last | null }) {
  const { w, h } = VIEW[layout];
  const ids = tables.map((t) => t.id);
  const drawn = last ? nodeIndex(ids, last.tableId) : -1;
  const size = CELL[layout].size;
  const head = chain[0]?.height ?? 0;
  return (
    <svg className={`sc-svg sc-${layout}`} viewBox={`0 0 ${w} ${h}`} aria-hidden="true" focusable="false">
      <line className="sc-lane" x1={cellCenter(layout, CHAIN_KEEP - 1).x - 24} y1={LANE_Y[layout]} x2={CELL[layout].head + 36} y2={LANE_Y[layout]} />
      {tables.map((t, i) => {
        const p = pts[i]!;
        const isDrawn = i === drawn;
        return (
          <g key={t.id} className={`sc-node ${famClass(t.id)}${isDrawn ? " is-last" : ""}`}>
            <circle className="halo" cx={p.x} cy={p.y} r="40" />
            <circle className="rim" cx={p.x} cy={p.y} r="26" />
            <circle className="core" cx={p.x} cy={p.y} r="11" />
            {isDrawn && last?.fresh ? <circle key={`d${last.height}`} className="ring-draw" cx={p.x} cy={p.y} r="26" /> : null}
            {isDrawn && last?.fresh ? <circle key={`t${last.height}`} className="ring-train" cx={p.x} cy={p.y} r="36" /> : null}
            <text className="code" x={p.x} y={p.y + 54} textAnchor="middle">
              {t.code}
            </text>
            <text className="nm" x={p.x} y={p.y + 72} textAnchor="middle">
              {SCENE_LABEL[t.id] ?? t.name}
            </text>
          </g>
        );
      })}
      {drawn >= 0 && last?.fresh ? <path key={`b${last.height}`} className={`sc-beam ${famClass(last.tableId)}`} d={beamPath(layout, pts[drawn]!)} pathLength="1" /> : null}
      <g key={`c${head}`} className={last?.fresh ? "sc-chain is-sliding" : "sc-chain"}>
        {chain.map((b, i) => {
          const c = cellCenter(layout, i);
          return (
            <g key={b.height} className={`sc-cell ${famClass(b.tableId)}${i === 0 ? " is-head" : ""}`}>
              <rect x={c.x - size / 2} y={c.y - size / 2} width={size} height={size} rx="5" />
            </g>
          );
        })}
      </g>
    </svg>
  );
}

export function SevenScene({ tables, initial }: { tables: readonly SceneTable[]; initial: readonly ChainBlock[] }) {
  const feed = useFeed();
  const ids = tables.map((t) => t.id);
  const [chain, setChain] = useState<ChainBlock[]>(() => initial.slice(0, CHAIN_KEEP));
  const [last, setLast] = useState<Last | null>(() => (initial[0] ? { height: initial[0].height, tableId: initial[0].tableId, fresh: false, recorded: false } : null));
  const seeded = useRef(initial.length > 0);

  // The first answer of the server reaches the page after the scene is drawn: take it as the chain, without playing the light.
  useEffect(() => {
    if (seeded.current || !feed.seed || feed.seed.length === 0) return;
    seeded.current = true;
    const rec = feed.source === "replay";
    const list = feed.seed.filter((a) => !rec || ids.includes(a.tableId)).sort((a, b) => b.height - a.height).slice(0, CHAIN_KEEP);
    if (list.length === 0) return;
    setChain(list.map((a) => ({ height: a.height, tableId: a.tableId })));
    setLast({ height: list[0]!.height, tableId: list[0]!.tableId, fresh: false, recorded: rec });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [feed.seed, feed.source]);

  useEffect(
    () =>
      feed.subscribe((a) => {
        if (a.recorded && !ids.includes(a.tableId) && !a.restart) return;
        setChain((c) => pushBlock(a.restart ? [] : c, { height: a.height, tableId: a.tableId }));
        setLast({ height: a.height, tableId: a.tableId, fresh: true, recorded: a.recorded });
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [feed],
  );

  // The cursor light: a CSS variable, moved at most once a frame, only for a fine pointer and no reduced motion.
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = root.current;
    if (!el || matchMedia("(prefers-reduced-motion: reduce)").matches || !matchMedia("(pointer: fine)").matches) return;
    let frame = 0;
    let x = 0;
    let y = 0;
    const paint = () => {
      frame = 0;
      el.style.setProperty("--mx", `${x}px`);
      el.style.setProperty("--my", `${y}px`);
    };
    const move = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      x = e.clientX - r.left;
      y = e.clientY - r.top;
      el.dataset.light = "on";
      if (!frame) frame = requestAnimationFrame(paint);
    };
    const leave = () => {
      el.dataset.light = "off";
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerleave", leave);
    return () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerleave", leave);
      if (frame) cancelAnimationFrame(frame);
    };
  }, []);

  const wide = nodePositions("wide", tables.length);
  const tall = nodePositions("tall", tables.length);
  const drawnTable = last ? tables.find((t) => t.id === last.tableId) : undefined;
  const caption = last
    ? `${last.recorded ? "Recorded block" : "Block"} ${last.height.toLocaleString("en-US")}: ${drawnTable ? `${drawnTable.code} ${drawnTable.name} was drawn. One simulation run won it, and the model of ${drawnTable.code} took one training step.` : "its table is not one of the seven launch tables, so no light runs."}`
    : "Waiting for the next block. When it comes, the table drawn lights up and its model takes one training step.";
  return (
    <div ref={root} className="sc" data-light="off">
      <div className="sc-glow" aria-hidden="true" />
      <Scene layout="wide" tables={tables} pts={wide} chain={chain} last={last} />
      <Scene layout="tall" tables={tables} pts={tall} chain={chain} last={last} />
      <p className="sc-caption" role="status" aria-live="polite">
        {caption}
      </p>
      <ul className="sc-legend" role="list">
        <li>
          <svg viewBox="0 0 28 28" width="20" height="20" aria-hidden="true" focusable="false">
            <circle className="lg-draw" cx="14" cy="14" r="10" />
          </svg>
          <span>
            <strong>Simulation.</strong> One table is drawn, miners search it, every node replays the winner.
          </span>
        </li>
        <li>
          <svg viewBox="0 0 28 28" width="20" height="20" aria-hidden="true" focusable="false">
            <circle className="lg-train" cx="14" cy="14" r="10" />
          </svg>
          <span>
            <strong>Model step.</strong> The same block trains that table&rsquo;s small AI model, on every node.
          </span>
        </li>
      </ul>
    </div>
  );
}
