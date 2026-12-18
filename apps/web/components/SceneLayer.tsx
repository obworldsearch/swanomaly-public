"use client";
// The living layer of the home page's hero: it waits for the first paint, asks the browser whether the
// machine and the visitor's settings allow motion, and only then fetches the canvas scene and lays it
// over the still image. It also moves the cursor light. Without script, with reduced motion, on a weak
// or battery-saving device, or if the scene cannot hold its frame rate, the still image stays and
// carries the same information.
import { useEffect, useRef, useState, type ComponentType } from "react";

import { chooseMode, readSignals } from "@/lib/mode";

import { useFeed } from "./ChainFeed";

import type { HeroCanvasProps } from "./HeroCanvas";

export interface SceneTable {
  id: number;
  code: string;
  name: string;
}

export function SceneLayer({ tables }: { tables: SceneTable[] }) {
  const root = useRef<HTMLDivElement>(null);
  const [Canvas, setCanvas] = useState<ComponentType<HeroCanvasProps> | null>(null);
  const { seed } = useFeed();

  // 1. Decide, then load the scene after the first paint.
  useEffect(() => {
    let cancelled = false;
    let idle = 0;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const run = async () => {
      const verdict = chooseMode(await readSignals());
      if (cancelled) return;
      const hero = root.current?.closest<HTMLElement>(".hero");
      if (!verdict.animate) {
        if (hero) hero.dataset.scene = "still";
        return;
      }
      const mod = await import("./HeroCanvas");
      if (!cancelled) setCanvas(() => mod.default);
    };
    const schedule = () => {
      const ric = (window as Window & { requestIdleCallback?: (cb: () => void, o?: { timeout: number }) => number }).requestIdleCallback;
      if (ric) idle = ric(() => void run(), { timeout: 2500 });
      else timer = setTimeout(() => void run(), 1200);
    };
    if (document.readyState === "complete") schedule();
    else window.addEventListener("load", schedule, { once: true });
    return () => {
      cancelled = true;
      window.removeEventListener("load", schedule);
      if (idle) (window as Window & { cancelIdleCallback?: (n: number) => void }).cancelIdleCallback?.(idle);
      if (timer) clearTimeout(timer);
    };
  }, []);

  // 2. The cursor light: a CSS variable, moved at most once a frame, only for a fine pointer and no reduced motion.
  useEffect(() => {
    const hero = root.current?.closest<HTMLElement>(".hero");
    if (!hero) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches || !matchMedia("(pointer: fine)").matches) return;
    let frame = 0;
    let x = 0;
    let y = 0;
    const paint = () => {
      frame = 0;
      hero.style.setProperty("--mx", `${x}px`);
      hero.style.setProperty("--my", `${y}px`);
    };
    const move = (e: PointerEvent) => {
      const r = hero.getBoundingClientRect();
      x = e.clientX - r.left;
      y = e.clientY - r.top;
      hero.dataset.light = "on";
      if (!frame) frame = requestAnimationFrame(paint);
    };
    const leave = () => {
      hero.dataset.light = "off";
    };
    hero.addEventListener("pointermove", move);
    hero.addEventListener("pointerleave", leave);
    return () => {
      hero.removeEventListener("pointermove", move);
      hero.removeEventListener("pointerleave", leave);
      if (frame) cancelAnimationFrame(frame);
    };
  }, []);

  return (
    <div ref={root} className="hero-fx" aria-hidden="true">
      <div className="hero-light" />
      {Canvas && seed ? <Canvas tables={tables} onStill={() => setCanvas(null)} /> : null}
    </div>
  );
}
