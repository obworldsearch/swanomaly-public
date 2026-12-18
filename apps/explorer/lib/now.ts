"use client";
// Seconds since the epoch, ticking every `ms`, known only after hydration: the server's clock differs from the
// visitor's, so the server renders fixed UTC times and the browser switches to "12 s ago" once it knows the time.
import { useEffect, useState } from "react";

export function useNow(ms = 2_000): number | null {
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    setNow(Date.now() / 1000);
    const t = setInterval(() => setNow(Date.now() / 1000), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

/** True when the visitor asks for less motion. Read in the browser only (never during server rendering). */
export const reducedMotion = (): boolean => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
