"use client";
// The drawing of one star with the body that passes in front of it, from the measured depth and duration. A drawing, not a picture: the
// page says so, and the measured light is next to it.
import { type ReactNode, useEffect, useRef } from "react";

import { useStageRoot } from "@swanomaly/ui/stage";

type Rgb = [number, number, number];
const HEAT: readonly (readonly [number, Rgb])[] = [
  [3500, [1, 0.5, 0.24]],
  [4800, [1, 0.64, 0.36]],
  [5700, [1, 0.78, 0.5]],
  [6500, [1, 0.9, 0.74]],
  [7600, [0.84, 0.89, 1]],
  [9600, [0.64, 0.75, 1]],
];
function colour(teff: number | null): Rgb {
  if (!teff) return HEAT[2]![1];
  for (let i = 1; i < HEAT.length; i++) {
    const [t, c] = HEAT[i]!;
    const [s, b] = HEAT[i - 1]!;
    if (teff < t) {
      const q = Math.min(1, Math.max(0, (teff - s) / (t - s)));
      return c.map((v, k) => b[k]! + (v - b[k]!) * q) as Rgb;
    }
  }
  return HEAT[5]![1];
}

export function StarScene({ teff, hours, depth, children }: { teff: number | null; /** Length of the dip; null when nothing passes. */ hours: number | null; depth: number; children: ReactNode }) {
  const el = useRef<HTMLDivElement>(null);
  const { engine } = useStageRoot();
  useEffect(() => {
    if (!engine || !el.current) return;
    const q = hours === null ? 0 : Math.min(0.6, Math.max(0.02, Math.sqrt(depth)));
    const half = hours === null ? 1 : Math.max(0.2, hours / 2);
    const col = colour(teff);
    const narrow = innerWidth < 760;
    let u = -0.25;
    let light = 1;
    const v = engine.view(el.current, {
      grab: false,
      draw(w, dt) {
        if (!engine.still) u = u > 1 ? 0 : u + dt / 9;
        const h = (engine.still ? 0.5 : Math.min(1, Math.max(0, u))) * 3.2 * half * 2 - 3.2 * half;
        const px = hours === null ? 9 : (h / half) * (1 + q) * 0.985;
        const cover = hours === null ? 0 : Math.min(1, Math.max(0, (1 + q - Math.hypot(px, 0.12)) / (2 * q)));
        light += (1 - cover * 0.45 - light) * 0.2;
        engine.drawStar(w, { x: narrow ? 0.1 : 0.42, y: narrow ? 0.12 : 0.1, size: narrow ? 0.5 : 0.56, q, px, py: 0.12, light, col });
      },
    });
    return () => v.remove();
  }, [engine, teff, hours, depth]);
  return (
    <div ref={el} className="stage is-full" data-theme="ink">
      <div className="stage__in rise">{children}</div>
      {hours === null ? null : <p className="stage__hint">A drawing made from the measured depth, duration and star. It is not a picture.</p>}
    </div>
  );
}
