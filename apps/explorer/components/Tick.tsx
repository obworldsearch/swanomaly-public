"use client";
// A number that counts up when it first scrolls into view (`intro`) and rolls to each new value after that. The server
// renders the final figure (hidden for a moment by CSS until the count starts, with two ways out: no script, or a count
// that never starts); an unknown value is the word "Unknown", never 0; the screen-reader text is always the final value.
// Reduced motion: the figure just shows.
import { useEffect, useRef, useState } from "react";

import { figure } from "@/lib/format";
import { tick } from "@/lib/figure";

export function Tick({ value, className, suffix, intro = true }: { value: number | null; className?: string; suffix?: string; intro?: boolean }) {
  const [shown, setShown] = useState<number | null>(value);
  const [phase, setPhase] = useState<"pending" | "run">(intro ? "pending" : "run");
  const holder = useRef<HTMLSpanElement>(null);
  const from = useRef<number | null>(value);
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
      if (!intro) {
        from.current = value;
        setPhase("run");
      } else {
        const el = holder.current;
        const go = () => animate(0, 1100);
        // Stays "pending" (final figure in place, hidden by CSS) until the count really starts.
        if (el && typeof IntersectionObserver !== "undefined") {
          io = new IntersectionObserver((entries) => {
            if (entries.some((e) => e.isIntersecting)) {
              io?.disconnect();
              go();
            }
          });
          io.observe(el);
        } else go();
      }
    } else animate(from.current ?? value, 600);
    return () => {
      cancelAnimationFrame(raf);
      io?.disconnect();
    };
  }, [value, intro]);

  return (
    <span ref={holder} className={className} data-tick={phase} data-unknown={value === null ? "" : undefined}>
      <span aria-hidden="true">{figure(shown)}{suffix}</span>
      <span className="sr-only">{figure(value)}{suffix}</span>
    </span>
  );
}
