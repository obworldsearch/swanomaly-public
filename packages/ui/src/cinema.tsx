"use client";
// Signature components (§16.8, ADR 0046). Styles live in cinema.css; motion follows the tokens and
// falls back to fades under prefers-reduced-motion.
import { type ReactNode, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";

import { renderSvg, sealParams } from "@swanomaly/seal";

import { FAMILIES } from "./families.ts";

/** The seal SVG with a per-instance id, so several seals on a page keep their own rim path. */
export function sealMarkup(hash: string, height: number, tableId: number, size: number, uid: string): string | null {
  try {
    return renderSvg(sealParams(hash, height, tableId), size).replaceAll('id="rim"', `id="rim-${uid}"`).replaceAll('href="#rim"', `href="#rim-${uid}"`);
  } catch {
    return null;
  }
}


/** The generative wax seal, embossed, under a slowly moving light. */
export function WaxSeal({ hash, height, tableId, size = 360, light = true }: { hash: string; height: number; tableId: number; size?: number; light?: boolean }) {
  const uid = useId().replace(/:/g, "");
  const svg = useMemo(() => sealMarkup(hash, height, tableId, size, uid), [hash, height, tableId, size, uid]);
  if (!svg) return <div role="status" className="skeleton aspect-square w-full" aria-label="Seal unavailable" />;
  return <div className={`seal seal-emboss ${light ? "seal-light" : ""}`} role="img" aria-label={`Seal of block ${height}`} dangerouslySetInnerHTML={{ __html: svg }} />;
}

/** Seal Stamp (§16.7): replays whenever the block changes. */
export function SealStamp({ hash, height, tableId, size = 360 }: { hash: string; height: number; tableId: number; size?: number }) {
  return (
    <div className="seal-stamp" key={hash}>
      <span className="seal-ripple" aria-hidden="true" />
      <div className="seal-face">
        <WaxSeal hash={hash} height={height} tableId={tableId} size={size} />
      </div>
    </div>
  );
}


// Seals are drawn in the browser one after another, each in its own task, so twenty of them never form one
// long task that blocks the page (total blocking time, FQ-321). Order is the order of mounting.
const sealQueue: Array<() => void> = [];
let sealPump = false;
function pumpSeals(): void {
  const job = sealQueue.shift();
  if (!job) {
    sealPump = false;
    return;
  }
  job();
  setTimeout(pumpSeals, 0);
}
function drawLater(job: () => void): () => void {
  sealQueue.push(job);
  if (!sealPump) {
    sealPump = true;
    setTimeout(pumpSeals, 0);
  }
  return () => {
    const i = sealQueue.indexOf(job);
    if (i >= 0) sealQueue.splice(i, 1);
  };
}

/** True once this card's turn to draw its seal has come, in the browser only. */
function useMounted(): boolean {
  const [m, setM] = useState(false);
  useEffect(() => drawLater(() => setM(true)), []);
  return m;
}

/** Envelope Card (§16.8): a block as a sealed envelope. The seal is drawn in the browser after the
 * page shows: twenty inline seals would weigh down the server HTML and delay the first paint (§17.8). */
export function EnvelopeCard({
  hash,
  height,
  tableId,
  live = false,
  children,
  sealSize = 112,
}: {
  hash: string;
  height: number;
  tableId: number;
  live?: boolean;
  children?: ReactNode;
  sealSize?: number;
}) {
  const mounted = useMounted();
  return (
    <div className={`envelope flex items-center gap-16 p-16 ${live ? "is-live" : ""}`}>
      <div className="envelope-seal aspect-square shrink-0">
        {!mounted ? null : live ? (
          <SealStamp hash={hash} height={height} tableId={tableId} size={sealSize * 2} />
        ) : (
          <WaxSeal hash={hash} height={height} tableId={tableId} size={sealSize * 2} light={false} />
        )}
      </div>
      <div className="flex min-w-0 flex-col gap-4">{children}</div>
    </div>
  );
}


const PLATE = 108; // plate width 96 + gap 12

/** The Draw (§16.7): family plates slide by and settle on the drawn table's family. */
export function DrawWheel({ tableId, height }: { tableId: number; height: number }) {
  const family = FAMILIES[Math.floor(tableId / 1000) - 1];
  const box = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const loops = 3;
  const plates = useMemo(() => Array.from({ length: FAMILIES.length * loops }, (_, i) => FAMILIES[i % FAMILIES.length]!), []);
  useLayoutEffect(() => {
    const w = box.current?.clientWidth ?? 0;
    const target = (loops - 1) * FAMILIES.length + (family ? family.ordinal - 1 : 0);
    // CSSOM, not a style attribute: the strict CSP forbids inline style attributes (§17.9).
    if (track.current) track.current.style.transform = `translateX(${w / 2 - (target * PLATE + 48)}px)`;
  }, [family, height]);
  return (
    <div className="draw-wheel" ref={box} role="img" aria-label={`Table drawn for block ${height}: ${family ? `${family.name} (${family.code})` : `table ${tableId}`}`}>
      <div className="draw-track py-8" ref={track}>
        {plates.map((f, i) => (
          <div key={i} className={`draw-plate ${f.code === family?.code && i >= (loops - 1) * FAMILIES.length ? "drawn" : ""}`} aria-hidden="true">
            <div>
              <div className="font-display text-22">{f.code}</div>
              <div className="caps text-text-secondary">{f.name.split(" ")[0]}</div>
            </div>
          </div>
        ))}
      </div>
      <span className="draw-pointer" aria-hidden="true" />
    </div>
  );
}


/** Animates a number from its previous value (deliberate, weighty: 700 ms, ease-enter). */
export function useTween(value: number, ms = 700): number {
  const [shown, setShown] = useState(value);
  const from = useRef(value);
  useEffect(() => {
    const reduce = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (reduce) {
      setShown(value);
      from.current = value;
      return;
    }
    const start = performance.now();
    const a = from.current;
    let raf = 0;
    const step = (t: number) => {
      const p = Math.min(1, (t - start) / ms);
      const e = 1 - (1 - p) ** 3;
      setShown(Math.round(a + (value - a) * e));
      if (p < 1) raf = requestAnimationFrame(step);
      else from.current = value;
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [value, ms]);
  return shown;
}
