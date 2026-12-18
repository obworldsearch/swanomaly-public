"use client";
// Pointer probe for a chart: a vertical cursor and the value under it, written with the CSSOM and textContent (no state, no
// inline style in the markup). Hidden from assistive technology: the table of values under every chart carries the data.
import { useRef } from "react";

export function ChartProbe({ at, text }: { at: readonly number[]; text: readonly string[] }) {
  const root = useRef<HTMLDivElement>(null);
  const cur = useRef<HTMLSpanElement>(null);
  const tip = useRef<HTMLSpanElement>(null);

  function move(e: React.PointerEvent<HTMLDivElement>) {
    const box = e.currentTarget.getBoundingClientRect();
    if (box.width === 0 || at.length === 0) return;
    const pct = ((e.clientX - box.left) / box.width) * 100;
    let best = 0;
    for (let i = 1; i < at.length; i++) if (Math.abs(at[i]! - pct) < Math.abs(at[best]! - pct)) best = i;
    const left = at[best]!;
    root.current?.setAttribute("data-on", "");
    cur.current?.style.setProperty("left", `${left}%`);
    if (tip.current) {
      tip.current.textContent = text[best] ?? "";
      tip.current.style.setProperty("left", `${Math.min(88, Math.max(12, left))}%`);
    }
  }
  const leave = () => root.current?.removeAttribute("data-on");

  return (
    <div ref={root} className="ex-chart__probe" aria-hidden="true" onPointerMove={move} onPointerLeave={leave}>
      <span ref={cur} className="ex-chart__cur" />
      <span ref={tip} className="ex-chart__tip" />
    </div>
  );
}
