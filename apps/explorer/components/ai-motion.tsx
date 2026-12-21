"use client";
// Motion of the AI pages. Every animated value follows one rule: the markup holds the final figure first (server render, no script,
// reduced motion), and the animation only walks to it. A value that changes later rolls from the old figure to the new one.
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { tick } from "@/lib/figure";
import { figure } from "@/lib/format";

const useIsoLayoutEffect = typeof window === "undefined" ? useEffect : useLayoutEffect;

/** True when the visitor asks for less motion; false on the server and until the browser has been asked. */
export function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    const q = matchMedia("(prefers-reduced-motion: reduce)");
    setReduced(q.matches);
    const on = () => setReduced(q.matches);
    q.addEventListener("change", on);
    return () => q.removeEventListener("change", on);
  }, []);
  return reduced;
}

const ease = (p: number) => 1 - (1 - p) ** 3;

/**
 * Follows `target` with an ease-out walk of `ms`. The first value is shown at once (no walk from nothing); null stays null. With reduced motion
 * the value jumps.
 */
export function useEased(target: number | null, ms = 600): number | null {
  const reduced = useReducedMotion();
  const [shown, setShown] = useState<number | null>(target);
  const at = useRef<number | null>(target);
  useEffect(() => {
    if (target === null || reduced || at.current === null || at.current === target) {
      at.current = target;
      setShown(target);
      return;
    }
    const from = at.current;
    const t0 = performance.now();
    let raf = 0;
    const step = (t: number) => {
      const p = Math.min(1, (t - t0) / ms);
      const v = from + (target - from) * ease(p);
      at.current = v;
      setShown(v);
      if (p < 1) raf = requestAnimationFrame(step);
      else at.current = target;
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [target, ms, reduced]);
  return shown;
}

/**
 * A whole number that counts up from 0 the first time it is seen (`intro`) and rolls to each new value after that. A rise flashes the figure
 * (`data-bump`, drawn by CSS; with reduced motion the figure is only replaced). Screen readers always get the final value.
 */
export function Count({ value, intro = true, className, suffix = "" }: { value: number | null; intro?: boolean; className?: string; suffix?: string }) {
  const [shown, setShown] = useState<number | null>(value);
  const [bump, setBump] = useState(0);
  const holder = useRef<HTMLSpanElement>(null);
  const target = useRef<number | null>(value);
  const cur = useRef<number | null>(value);
  const introDone = useRef(!intro);

  const show = (v: number | null) => {
    cur.current = v;
    setShown(v);
  };

  // Before the first paint: if the figure will count up, start it from 0 so the final figure never flashes first.
  useIsoLayoutEffect(() => {
    if (intro && value !== null && !matchMedia("(prefers-reduced-motion: reduce)").matches) show(0);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
    let raf = 0;
    let io: IntersectionObserver | null = null;
    const run = (a: number, b: number, ms: number) => {
      const t0 = performance.now();
      const step = (t: number) => {
        const p = Math.min(1, (t - t0) / ms);
        show(tick(a, b, p));
        if (p < 1) raf = requestAnimationFrame(step);
      };
      raf = requestAnimationFrame(step);
    };
    if (value === null || reduced) {
      introDone.current = true;
      target.current = value;
      show(value);
    } else if (!introDone.current) {
      const el = holder.current;
      const begin = () => {
        introDone.current = true;
        target.current = value;
        run(0, value, 1100);
      };
      if (el && typeof IntersectionObserver !== "undefined") {
        io = new IntersectionObserver((entries) => {
          if (entries.some((e) => e.isIntersecting)) {
            io?.disconnect();
            begin();
          }
        });
        io.observe(el);
      } else begin();
    } else if (target.current !== value) {
      const rose = value > (target.current ?? value);
      target.current = value;
      if (rose) setBump((n) => n + 1);
      run(cur.current ?? value, value, 500);
    }
    return () => {
      cancelAnimationFrame(raf);
      io?.disconnect();
    };
  }, [value, intro]);

  return (
    <span ref={holder} className={className} data-bump={bump % 2 === 0 ? "a" : "b"} data-bumped={bump > 0 ? "" : undefined}>
      <span aria-hidden="true">
        {figure(shown)}
        {suffix}
      </span>
      <span className="sr-only">
        {figure(value)}
        {suffix}
      </span>
    </span>
  );
}
