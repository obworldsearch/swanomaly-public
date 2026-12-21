"use client";
// The living field of addresses: one point for every address the chain has shown (one for a group of them when there are more
// than the canvas can draw), placed on a sunflower spiral in the order they were first seen: the oldest at the centre, the
// newest on the rim. Colour is the role an address was first seen in, always with a legend and a readout in words. A slider
// replays the growth block by block. With 10 addresses the points are large and far apart; with 100,000 they are specks that
// glow where the field is dense. The server draws the still picture (SVG, a sample of at most STILL_CAP points); the canvas
// takes over when the page is idle, never on a device that asks to save data or has little memory or few cores. Reduced
// motion: the same picture, drawn once, no intro, no birth rings, no play button.
import { useEffect, useId, useMemo, useRef, useState } from "react";

import type { AddressPoint } from "@swanomaly/sdk";

import { figure } from "@/lib/format";
import { ROLE_KEYS, ROLE_TEXT, blocksText, bornThrough, bucketBlocks, dotRadius, fieldPlan, pointsThrough, sunflower, type FieldPlan } from "@/lib/net-history";
import { reducedMotion } from "@/lib/now";

const CANVAS_CAP = 12_000;
const STILL_CAP = 600;
const TONES = ["--theme-data-1", "--theme-data-2", "--theme-data-3", "--theme-data-4"];
const TAU = Math.PI * 2;
const STEP_MS = 70;

function lowPower(): boolean {
  const n = navigator as Navigator & { deviceMemory?: number; connection?: { saveData?: boolean } };
  return Boolean(n.connection?.saveData) || (n.deviceMemory !== undefined && n.deviceMemory <= 2) || (n.hardwareConcurrency !== undefined && n.hardwareConcurrency <= 2);
}

const ease = (p: number) => 1 - (1 - p) ** 3;

export function NetField({ series, blocksPerPoint, compact = false }: { series: AddressPoint[]; blocksPerPoint: number; compact?: boolean }) {
  const last = series.length - 1;
  const [through, setThrough] = useState(last);
  const [playing, setPlaying] = useState(false);
  const [live, setLive] = useState(false);
  const [hover, setHover] = useState<number | null>(null);
  const [reduce, setReduce] = useState(false);
  const follow = useRef(true);
  const id = useId();

  const plan = useMemo(() => fieldPlan(series, CANVAS_CAP), [series]);
  const still = useMemo(() => fieldPlan(series, STILL_CAP), [series]);

  // New data: a visitor who has not moved the slider stays at the newest block.
  useEffect(() => {
    if (follow.current) setThrough(series.length - 1);
    else setThrough((t) => Math.min(t, series.length - 1));
  }, [series]);

  const planRef = useRef<FieldPlan>(plan);
  const throughRef = useRef(through);
  const hoverRef = useRef<number | null>(null);
  const seenCount = useRef<number | null>(null);
  const births = useRef(new Map<number, number>());
  const intro = useRef<{ start: number; dur: number } | null>(null);
  const redraw = useRef<() => void>(() => {});
  planRef.current = plan;
  throughRef.current = through;
  hoverRef.current = hover;

  // Points that were not there at the last update are born with a ring of light (a short pulse, never a loop).
  useEffect(() => {
    const visible = pointsThrough(plan, through);
    const before = seenCount.current;
    seenCount.current = visible;
    if (before !== null && visible > before && visible - before <= 400 && !reducedMotion()) {
      const t = performance.now();
      for (let j = before; j < visible; j++) births.current.set(j, t);
    }
    redraw.current();
  }, [plan, through]);
  useEffect(() => redraw.current(), [hover]);

  useEffect(() => {
    setReduce(reducedMotion());
    if (lowPower()) return;
    let off = false;
    const start = () => {
      const idle = (window as Window & { requestIdleCallback?: (f: () => void, o?: { timeout: number }) => number }).requestIdleCallback;
      if (idle) idle(() => !off && setLive(true), { timeout: 2500 });
      else setTimeout(() => !off && setLive(true), 1200);
    };
    if (document.readyState === "complete") start();
    else window.addEventListener("load", start, { once: true });
    return () => {
      off = true;
      window.removeEventListener("load", start);
    };
  }, []);

  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!live || !el || !ctx) return;
    const calm = reducedMotion();
    let colours = TONES.map(() => "#9ab");
    let line = "#555";
    let bright = "#fff";
    let dark = true;
    const readTheme = () => {
      const css = getComputedStyle(document.documentElement);
      colours = TONES.map((v) => css.getPropertyValue(v).trim() || "#9ab");
      line = css.getPropertyValue("--theme-hairline").trim() || line;
      bright = css.getPropertyValue("--theme-text").trim() || bright;
      dark = document.documentElement.getAttribute("data-theme") !== "paper";
      draw(performance.now());
    };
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
    let raf = 0;
    let visibleOnScreen = true;
    // The picture waits for the field to be on screen, then unrolls the history once (never under reduced motion).
    let started = calm;
    const geometry = () => {
      const R = Math.min(w, h) / 2 - 12;
      const n = planRef.current.count;
      return { cx: w / 2, cy: h / 2, R, n, r: dotRadius(n, R, 1.05, compact ? 6 : 10) };
    };
    function draw(t: number) {
      cancelAnimationFrame(raf);
      if (!ctx) return;
      const p = planRef.current;
      const { cx, cy, R, n, r } = geometry();
      if (w < 40 || h < 40) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);
      ctx.strokeStyle = line;
      ctx.lineWidth = 1;
      for (const k of [0.34, 0.67, 1]) {
        ctx.globalAlpha = k === 1 ? 0.85 : 0.5;
        ctx.beginPath();
        ctx.arc(cx, cy, R * k, 0, TAU);
        ctx.stroke();
      }
      let vis = started ? pointsThrough(p, throughRef.current) : 0;
      let animating = false;
      if (intro.current) {
        const q = (t - intro.current.start) / intro.current.dur;
        if (q >= 1) intro.current = null;
        else {
          vis = Math.floor(vis * ease(Math.max(0, q)));
          animating = true;
        }
      }
      ctx.globalCompositeOperation = dark && n > 400 ? "lighter" : "source-over";
      for (let role = 0; role < 4; role++) {
        ctx.fillStyle = colours[role]!;
        ctx.globalAlpha = n > 3000 ? 0.7 : 0.92;
        ctx.beginPath();
        for (let j = 0; j < vis; j++) {
          if (p.role[j] !== role) continue;
          const [x, y] = sunflower(j, n);
          const px = cx + x * R;
          const py = cy + y * R;
          ctx.moveTo(px + r, py);
          ctx.arc(px, py, r, 0, TAU);
        }
        ctx.fill();
      }
      ctx.globalCompositeOperation = "source-over";
      // Births: a ring that opens around each new point and fades.
      if (births.current.size > 0) {
        ctx.lineWidth = 1.5;
        for (const [j, born] of births.current) {
          const age = t - born;
          if (age > 2400 || j >= vis) {
            if (age > 2400) births.current.delete(j);
            continue;
          }
          animating = true;
          const q = age / 2400;
          const [x, y] = sunflower(j, n);
          ctx.strokeStyle = colours[p.role[j]!]!;
          ctx.globalAlpha = 0.9 * (1 - q);
          ctx.beginPath();
          ctx.arc(cx + x * R, cy + y * R, r + 4 + 26 * ease(q), 0, TAU);
          ctx.stroke();
        }
      }
      // The newest point and the hovered one carry a light mark.
      ctx.globalAlpha = 1;
      ctx.strokeStyle = bright;
      ctx.lineWidth = 1.25;
      const mark = (j: number, extra: number) => {
        const [x, y] = sunflower(j, n);
        ctx.beginPath();
        ctx.arc(cx + x * R, cy + y * R, r + extra, 0, TAU);
        ctx.stroke();
      };
      if (vis > 0) mark(vis - 1, 3);
      const hv = hoverRef.current;
      if (hv !== null && hv < vis) mark(hv, 5);
      ctx.globalAlpha = 1;
      if (animating && !calm && visibleOnScreen && document.visibilityState === "visible") raf = requestAnimationFrame(draw);
    }
    redraw.current = () => draw(performance.now());
    size();
    readTheme();
    const mo = new MutationObserver(readTheme);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const ro = new ResizeObserver(() => {
      size();
      draw(performance.now());
    });
    ro.observe(el);
    const io = new IntersectionObserver((entries) => {
      visibleOnScreen = entries.some((e) => e.isIntersecting);
      if (visibleOnScreen && !started) {
        started = true;
        intro.current = { start: performance.now(), dur: 1700 };
      }
      draw(performance.now());
    });
    io.observe(el);

    // The nearest visible point to the pointer: the readout names the blocks that revealed it.
    let pending = 0;
    const onMove = (e: PointerEvent) => {
      cancelAnimationFrame(pending);
      pending = requestAnimationFrame(() => {
        const rect = el.getBoundingClientRect();
        const { cx, cy, R, n, r } = geometry();
        const mx = e.clientX - rect.left - cx;
        const my = e.clientY - rect.top - cy;
        const p = planRef.current;
        const vis = pointsThrough(p, throughRef.current);
        let best = -1;
        let bestD = Math.max(10, r + 6) ** 2;
        for (let j = 0; j < vis; j++) {
          const [x, y] = sunflower(j, n);
          const d = (x * R - mx) ** 2 + (y * R - my) ** 2;
          if (d < bestD) {
            bestD = d;
            best = j;
          }
        }
        setHover(best < 0 ? null : best);
      });
    };
    const onLeave = () => setHover(null);
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerleave", onLeave);
    const wake = () => draw(performance.now());
    document.addEventListener("visibilitychange", wake);
    return () => {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(pending);
      mo.disconnect();
      ro.disconnect();
      io.disconnect();
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerleave", onLeave);
      document.removeEventListener("visibilitychange", wake);
      redraw.current = () => {};
    };
  }, [live, compact]);

  // Replay: one bucket at a time, started by the visitor.
  useEffect(() => {
    if (!playing) return;
    follow.current = false;
    let raf = 0;
    let at = performance.now();
    let cur = throughRef.current >= last ? -1 : throughRef.current;
    const step = (t: number) => {
      if (t - at >= STEP_MS) {
        at = t;
        cur += 1;
        setThrough(Math.min(cur, last));
        if (cur >= last) {
          setPlaying(false);
          follow.current = true;
          return;
        }
      }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [playing, last]);

  const born = useMemo(() => bornThrough(series, through), [series, through]);
  const shown = series[Math.min(through, last)]?.total ?? 0;
  const range = bucketBlocks(Math.min(through, last), series);
  const at = hover === null ? null : { role: ROLE_KEYS[plan.role[hover]!]!, blocks: bucketBlocks(plan.bucket[hover]!, series) };
  const stillPoints = useMemo(() => {
    const n = still.count;
    const R = 94;
    const r = dotRadius(n, R, 0.55, compact ? 3 : 4.6);
    const upTo = pointsThrough(still, last);
    return Array.from({ length: upTo }, (_, j) => {
      const [x, y] = sunflower(j, n);
      return { x: Math.round((x * R) * 100) / 100, y: Math.round((y * R) * 100) / 100, r: Math.round(r * 100) / 100, role: still.role[j]! };
    });
  }, [still, last, compact]);

  return (
    <figure className="net-field" data-live={live ? "true" : "false"} data-compact={compact || undefined}>
      <div className="net-field__frame">
        <svg className="net-field__still" viewBox="-100 -100 200 200" aria-hidden="true" focusable="false">
          {[0.34, 0.67, 1].map((k) => (
            <circle key={k} cx="0" cy="0" r={94 * k} className="net-field__ring" />
          ))}
          {stillPoints.map((p, i) => (
            <circle key={i} cx={p.x} cy={p.y} r={p.r} className={`net-field__dot net-role-${p.role}`} />
          ))}
        </svg>
        {live ? <canvas ref={canvas} className="net-field__canvas" aria-hidden="true" /> : null}
        {series.length === 0 ? <p className="net-field__empty">No address yet</p> : null}
      </div>
      <figcaption className="net-field__cap">
        <ul className="net-legend" aria-label="First role of each address">
          {ROLE_KEYS.map((k, i) => (
            <li key={k} className={`net-legend__item net-role-${i}`}>
              <span className="net-legend__dot" aria-hidden="true" />
              <span className="net-legend__label">{ROLE_TEXT[k].label}</span>
              <span className="net-legend__n t-num">{figure(born[k])}</span>
            </li>
          ))}
        </ul>
        {compact ? null : (
          <div className="net-scrub">
            {reduce ? null : (
              <button type="button" className="net-scrub__play" onClick={() => setPlaying((p) => !p)} aria-pressed={playing} aria-label={playing ? "Pause the replay" : "Replay the growth"}>
                <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
                  {playing ? <path d="M4 3h3v10H4zM9 3h3v10H9z" fill="currentColor" /> : <path d="M4 2.5v11l9-5.5z" fill="currentColor" />}
                </svg>
              </button>
            )}
            <input
              id={`${id}-range`}
              className="net-scrub__range"
              aria-label="Replay the growth: addresses seen through this block"
              type="range"
              min={0}
              max={Math.max(0, last)}
              step={1}
              value={Math.min(through, Math.max(0, last))}
              disabled={series.length < 2}
              aria-valuetext={`Through ${blocksText(range)}: ${figure(shown)} addresses`}
              onChange={(e) => {
                setPlaying(false);
                const v = Number(e.target.value);
                follow.current = v >= last;
                setThrough(v);
              }}
            />
          </div>
        )}
        <p className="net-field__readout" role="status">
          {at ? (
            <>
              First seen {ROLE_TEXT[at.role].first} in {blocksText(at.blocks)}.
            </>
          ) : (
            <>
              {figure(shown)} {shown === 1 ? "address" : "addresses"} seen through {blocksText(range)}.
            </>
          )}
        </p>
        <p className="net-field__note">
          One point per {plan.per > 1 ? `${figure(plan.per)} addresses` : "address"}, in the order they were first seen: the oldest at the centre, the newest on the rim. Colour is the role an address was first seen in.
          {blocksPerPoint > 1 ? ` The replay moves ${figure(blocksPerPoint)} blocks at a time.` : ""}
        </p>
      </figcaption>
    </figure>
  );
}
