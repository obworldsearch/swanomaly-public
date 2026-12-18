"use client";
// A number that counts up when it first scrolls into view and rolls to each new value after that.
// The server renders the final figure (and hides it for a moment with CSS until the count starts, so
// there is no flash of the full number), an unknown value is the word "Unknown", never 0, and the
// screen-reader text is always the final value. Reduced motion: the figure just shows.
import { useEffect, useRef, useState } from "react";

import { figure, tick } from "@/lib/scene";

export function Tick({ value, className }: { value: number | null; className?: string }) {
  const [shown, setShown] = useState<number | null>(value);
  const [phase, setPhase] = useState<"pending" | "run">("pending");
  const holder = useRef<HTMLSpanElement>(null);
  const from = useRef<number | null>(null);
  const first = useRef(true);

  useEffect(() => {
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (value === null || reduce) {
      setShown(value);
      from.current = value;
      first.current = false;
      setPhase("run");
      return;
    }
    let raf = 0;
    let io: IntersectionObserver | null = null;
    const animate = (a: number, ms: number) => {
      const start = performance.now();
      const step = (t: number) => {
        const p = Math.min(1, (t - start) / ms);
        setShown(tick(a, value, p));
        if (p < 1) raf = requestAnimationFrame(step);
        else from.current = value;
      };
      setShown(a);
      setPhase("run");
      raf = requestAnimationFrame(step);
    };
    if (first.current) {
      first.current = false;
      // Show the start of the count at once (the server's figure is hidden until now), then count when it is seen.
      setShown(0);
      setPhase("run");
      const go = () => animate(0, 1300);
      const el = holder.current;
      if (el && typeof IntersectionObserver !== "undefined") {
        io = new IntersectionObserver((entries) => {
          if (entries.some((e) => e.isIntersecting)) {
            io?.disconnect();
            go();
          }
        });
        io.observe(el);
      } else go();
    } else animate(from.current ?? value, 700);
    return () => {
      cancelAnimationFrame(raf);
      io?.disconnect();
    };
  }, [value]);

  return (
    <span ref={holder} className={className} data-tick={phase} data-unknown={value === null ? "" : undefined}>
      <span aria-hidden="true">{figure(shown)}</span>
      <span className="sr-only">{figure(value)}</span>
    </span>
  );
}
