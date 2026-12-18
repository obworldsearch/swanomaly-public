"use client";
// The dashboard's compact constellation. The server draws the still picture of the last blocks (an SVG from the same
// layout rule); the canvas scene is fetched only after the page has loaded and is idle, and never on a device that asks to
// save data or has little memory or few cores: those keep the still picture, which says the same thing.
import dynamic from "next/dynamic";
import { useEffect, useMemo, useState } from "react";

import { GROUP_NAMES } from "@swanomaly/ui";

import { familyOfTable } from "@/lib/activity";
import { stillStars } from "@/lib/still";

import type { ChainBlock } from "./ChainProvider";

const Scene = dynamic(() => import("./Scene"), { ssr: false });

const GROUPS = Object.keys(GROUP_NAMES);

function lowPower(): boolean {
  const n = navigator as Navigator & { deviceMemory?: number; connection?: { saveData?: boolean } };
  return Boolean(n.connection?.saveData) || (n.deviceMemory !== undefined && n.deviceMemory <= 2) || (n.hardwareConcurrency !== undefined && n.hardwareConcurrency <= 2);
}

export function MiniConstellation({ blocks }: { blocks: ChainBlock[] }) {
  const [scene, setScene] = useState(false);
  // The picture is redrawn every ten blocks: a star more is not worth a new layout of the whole field.
  const bucket = blocks.length ? Math.floor(blocks[0]!.height / 10) : -1;
  const frozen = useMemo(() => blocks, [bucket, blocks.length === 0]); // eslint-disable-line react-hooks/exhaustive-deps
  const stars = useMemo(() => stillStars(frozen), [frozen]);

  useEffect(() => {
    if (lowPower()) return;
    let off = false;
    const start = () => {
      const idle = (window as Window & { requestIdleCallback?: (f: () => void, o?: { timeout: number }) => number }).requestIdleCallback;
      if (idle) idle(() => !off && setScene(true), { timeout: 2500 });
      else setTimeout(() => !off && setScene(true), 1200);
    };
    if (document.readyState === "complete") start();
    else window.addEventListener("load", start, { once: true });
    return () => {
      off = true;
      window.removeEventListener("load", start);
    };
  }, []);

  const groupCounts = useMemo(() => {
    const n = new Map<string, number>();
    for (const b of frozen) {
      const g = familyOfTable(b.table_id)?.group;
      if (g) n.set(g, (n.get(g) ?? 0) + 1);
    }
    return [...n].sort((a, b) => b[1] - a[1]);
  }, [frozen]);
  const top = groupCounts[0];
  const label = `Constellation of the last ${frozen.length} blocks${top ? `, most in ${GROUP_NAMES[top[0] as keyof typeof GROUP_NAMES]}` : ""}. Angle shows the science group, distance from the centre the order of blocks, brightness the rarity.`;

  return (
    <figure className="ex-scene" data-scene={scene ? "live" : "still"}>
      <div className="ex-scene__frame">
        <svg className="ex-scene__still" viewBox="0 0 100 100" role="img" aria-label={label} preserveAspectRatio="xMidYMid meet">
          {[0.18, 0.42, 0.68, 0.98].map((k) => (
            <circle key={k} cx="50" cy="50" r={46 * k} className="ex-scene__ring" />
          ))}
          {GROUPS.map((g, i) => {
            const a = (i / GROUPS.length) * Math.PI * 2;
            return <line key={g} x1={50 + Math.cos(a) * 46 * 0.18} y1={50 + Math.sin(a) * 46 * 0.18} x2={50 + Math.cos(a) * 46} y2={50 + Math.sin(a) * 46} className="ex-scene__ring" />;
          })}
          {stars.map((s, i) => (
            <circle key={i} cx={s.x} cy={s.y} r={s.r * 1.1} opacity={0.35 + 0.65 * s.o} className={`ex-scene__star fam-${s.group}`} />
          ))}
        </svg>
        {scene ? <Scene blocks={blocks} label={label} /> : null}
      </div>
      <figcaption className="ex-scene__cap">
        {frozen.length > 0 ? `Last ${frozen.length} blocks by science group` : "Blocks appear here as they arrive"}
      </figcaption>
    </figure>
  );
}
