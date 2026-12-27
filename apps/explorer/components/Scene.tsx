"use client";
// The compact constellation: the blocks of the chain as stars, angle by science group (the family colours), distance from the
// centre by order (newest on the rim), size and brightness by rarity. A new block is born with a ring of light. Canvas 2D,
// a sway of a few degrees over a minute, paused while hidden, one still frame under reduced motion. It is drawn from the
// same layout rule as the server's still picture (lib/still.ts), so nothing jumps when it takes over.
import { useEffect, useRef } from "react";

import { GROUP_NAMES } from "@swanomaly/ui";

import { stillStars, type StillStar } from "@/lib/still";

import type { ChainBlock } from "./ChainProvider";

const GROUPS = Object.keys(GROUP_NAMES);
const VAR: Record<string, string> = {
  earth: "--theme-family-earth",
  water: "--theme-family-water",
  space: "--theme-family-space",
  infrastructure: "--theme-family-infra",
  energy: "--theme-family-energy",
  economy: "--theme-family-economy",
  life: "--theme-family-life",
  science: "--theme-family-science",
};
const SHORT: Record<string, string> = { earth: "EARTH", water: "WATER", space: "SPACE", infrastructure: "INFRA", energy: "ENERGY", economy: "ECONOMY", life: "LIFE", science: "SCIENCE" };

export default function Scene({ blocks, label }: { blocks: ChainBlock[]; label: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const live = useRef<{ stars: StillStar[]; heights: number[] }>({ stars: [], heights: [] });
  const born = useRef(new Map<number, number>());
  const from = useRef<StillStar[] | null>(null);
  const moved = useRef(0);

  // New data: tween from the old layout to the new one, and light the blocks that were not there before.
  useEffect(() => {
    const stars = stillStars(blocks);
    const heights = blocks.map((b) => b.height);
    const prev = live.current;
    const now = performance.now();
    if (prev.heights.length > 0) {
      const known = new Set(prev.heights);
      heights.forEach((h) => !known.has(h) && born.current.set(h, now));
      // The old positions of the blocks that stay, in the new order.
      const old = new Map(prev.heights.map((h, i) => [h, prev.stars[i]!] as const));
      from.current = heights.map((h, i) => old.get(h) ?? stars[i]!);
      moved.current = now;
    }
    live.current = { stars, heights };
  }, [blocks]);

  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!el || !ctx) return;
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    let colours: Record<string, string> = {};
    let text = "#999";
    let line = "#555";
    let bright = "#fff";
    const readTheme = () => {
      const css = getComputedStyle(document.documentElement);
      colours = Object.fromEntries(GROUPS.map((g) => [g, css.getPropertyValue(VAR[g]!).trim() || "#aaa"]));
      text = css.getPropertyValue("--theme-text-secondary").trim() || text;
      line = css.getPropertyValue("--theme-hairline").trim() || line;
      bright = css.getPropertyValue("--theme-text").trim() || bright;
    };
    readTheme();
    const mo = new MutationObserver(readTheme);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

    let w = 0;
    let h = 0;
    let dpr = 1;
    const size = () => {
      dpr = Math.min(2, window.devicePixelRatio || 1);
      w = el.clientWidth;
      h = el.clientHeight;
      el.width = Math.round(w * dpr);
      el.height = Math.round(h * dpr);
    };
    size();
    const ro = new ResizeObserver(() => {
      size();
      draw(performance.now());
    });
    ro.observe(el);

    let raf = 0;
    let visible = true;
    const ease = (p: number) => 1 - (1 - p) ** 3;
    function draw(t: number) {
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const cx = w / 2;
      const cy = h / 2;
      const R = Math.max(0, Math.min(w, h) / 2 - 22); // a hidden canvas has no size: a negative radius throws
      // Rings and spokes: hairlines of the theme.
      ctx.strokeStyle = line;
      ctx.lineWidth = 1;
      for (const k of [0.18, 0.42, 0.68, 0.98]) {
        ctx.globalAlpha = k > 0.9 ? 0.9 : 0.55;
        ctx.beginPath();
        ctx.arc(cx, cy, R * k, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.globalAlpha = 0.4;
      GROUPS.forEach((g, i) => {
        const a = (i / GROUPS.length) * Math.PI * 2;
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(a) * R * 0.18, cy + Math.sin(a) * R * 0.18);
        ctx.lineTo(cx + Math.cos(a) * R, cy + Math.sin(a) * R);
        ctx.stroke();
      });
      ctx.globalAlpha = 1;
      ctx.fillStyle = text;
      ctx.font = `600 ${w < 360 ? 9 : 10}px "Inter Variable", system-ui, sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      GROUPS.forEach((g, i) => {
        const a = ((i + 0.5) / GROUPS.length) * Math.PI * 2;
        ctx.fillText(SHORT[g] ?? g, cx + Math.cos(a) * (R + 12), cy + Math.sin(a) * (R + 12));
      });

      const { stars, heights } = live.current;
      const sway = reduce ? 0 : Math.sin(t / 9000) * 0.05;
      const p = from.current ? ease(Math.min(1, (t - moved.current) / 700)) : 1;
      if (p >= 1) from.current = null;
      const place = (s: StillStar, i: number) => {
        const f = from.current?.[i];
        const x = f ? f.x + (s.x - f.x) * p : s.x;
        const y = f ? f.y + (s.y - f.y) * p : s.y;
        const dx = (x - 50) / 46;
        const dy = (y - 50) / 46;
        const c = Math.cos(sway);
        const sn = Math.sin(sway);
        return [cx + (dx * c - dy * sn) * R, cy + (dx * sn + dy * c) * R] as const;
      };
      ctx.globalCompositeOperation = "source-over";
      stars.forEach((s, i) => {
        const [x, y] = place(s, i);
        const col = colours[s.group] ?? text;
        const birth = born.current.get(heights[i]!);
        const age = birth === undefined ? 9999 : t - birth;
        const grow = age < 1400 ? 1 + 1.6 * (1 - ease(age / 1400)) : 1;
        const r = (1.6 + s.r * 1.6) * grow;
        ctx.fillStyle = col;
        ctx.globalAlpha = 0.16 * s.o;
        ctx.beginPath();
        ctx.arc(x, y, r * 3.4, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 0.35 + 0.65 * s.o;
        ctx.beginPath();
        ctx.arc(x, y, r, 0, Math.PI * 2);
        ctx.fill();
        if (age < 2200 && !reduce) {
          const q = age / 2200;
          ctx.strokeStyle = col;
          ctx.globalAlpha = 0.8 * (1 - q);
          ctx.lineWidth = 1.5;
          ctx.beginPath();
          ctx.arc(x, y, 6 + 34 * ease(q), 0, Math.PI * 2);
          ctx.stroke();
        }
      });
      // The newest block carries a light mark.
      if (stars[0]) {
        const [x, y] = place(stars[0], 0);
        ctx.globalAlpha = 1;
        ctx.strokeStyle = bright;
        ctx.lineWidth = 1.25;
        ctx.beginPath();
        ctx.arc(x, y, 7, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;
      if (!reduce && visible && document.visibilityState === "visible") raf = requestAnimationFrame(draw);
    }
    draw(performance.now());
    const io = new IntersectionObserver((entries) => {
      visible = entries.some((e) => e.isIntersecting);
      cancelAnimationFrame(raf);
      if (visible) raf = requestAnimationFrame(draw);
    });
    io.observe(el);
    const wake = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(draw);
    };
    document.addEventListener("visibilitychange", wake);
    return () => {
      cancelAnimationFrame(raf);
      mo.disconnect();
      ro.disconnect();
      io.disconnect();
      document.removeEventListener("visibilitychange", wake);
    };
  }, []);

  return <canvas ref={canvas} className="ex-scene__canvas" role="img" aria-label={label} />;
}
