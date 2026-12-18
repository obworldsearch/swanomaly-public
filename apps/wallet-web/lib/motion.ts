"use client";
// Motion of the wallet: one count-up for the balance and the reduced-motion check. Reduced-motion readers get the final
// value at once; nothing else moves.
import { useEffect, useRef, useState } from "react";

export const reducedMotion = () => typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

/** The last value each balance showed in this tab: the count-up from zero happens once per session, later visits start there. */
const shown = new Map<string, number>();

/**
 * A figure that rolls to its value: from zero the first time it is known (about 1.1 s, a long settle), from the value on
 * screen afterwards (0.6 s). `null` while the value is unknown: it is never turned into 0.
 */
export function useCountUp(target: number | null, key: string): number | null {
  const [value, setValue] = useState<number | null>(() => (target === null ? null : (shown.get(key) ?? (reducedMotion() ? target : 0))));
  const from = useRef<number | null>(value);
  useEffect(() => {
    if (target === null) return;
    const start = from.current ?? 0;
    if (reducedMotion() || start === target) {
      shown.set(key, target);
      from.current = target;
      setValue(target);
      return;
    }
    const first = !shown.has(key);
    const ms = first ? 1100 : 600;
    const t0 = performance.now();
    let raf = 0;
    const step = (t: number) => {
      const p = Math.min(1, (t - t0) / ms);
      const e = 1 - (1 - p) ** 4;
      const v = Math.round(start + (target - start) * e);
      from.current = v;
      setValue(v);
      if (p < 1) raf = requestAnimationFrame(step);
      else shown.set(key, target);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [target, key]);
  return target === null ? null : (value ?? target);
}
