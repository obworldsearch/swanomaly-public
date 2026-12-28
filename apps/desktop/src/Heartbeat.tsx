// The hashrate heartbeat (premium direction, signature moment 6): live attempts per second as a calm trace that glides
// left, with a soft pulse at its head for every reading and a tick for every share found. Canvas, hand-written, no dependency.
// Reduced motion: the same trace, redrawn when a reading arrives, with no gliding and no pulse. The text alternative of the
// canvas says what it shows; the figure beside it is real text.
import { useEffect, useRef } from "react";

import { type Sample, WINDOW_MS, describeTrace, rateParts, shareTicks, trace } from "./heartbeat.ts";
import { useReducedMotion } from "./hooks.ts";

const H = 132;
const PAD = 14;

interface Colors {
  line: string;
  grid: string;
  text: string;
  tick: string;
  accent: string;
}

function readColors(el: HTMLElement): Colors {
  const cs = getComputedStyle(el);
  const v = (name: string, fallback: string) => cs.getPropertyValue(name).trim() || fallback;
  return {
    line: v("--beat", "#6FE3C8"),
    grid: v("--theme-hairline", "#2A2A33"),
    text: v("--theme-text-secondary", "#A2A5AE"),
    tick: v("--theme-text", "#F6F5F1"),
    accent: v("--theme-accent", "#FF4A1C"),
  };
}

/** Same colour with another opacity, for hex colours and `rgb()` alike. */
function alpha(color: string, a: number): string {
  const hex = /^#([0-9a-f]{6})$/i.exec(color);
  if (hex) {
    const n = parseInt(hex[1]!, 16);
    return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
  }
  const rgb = /^rgba?\(([^)]+)\)$/.exec(color);
  if (rgb) {
    const [r, g, b] = rgb[1]!.split(",").map((x) => x.trim());
    return `rgba(${r}, ${g}, ${b}, ${a})`;
  }
  return color;
}

export function Heartbeat({ samples, running, rate, sharesTotal }: { samples: Sample[]; running: boolean; rate: number | null; sharesTotal: number }) {
  const wrap = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const reduced = useReducedMotion();
  // The newest samples are read inside the animation frame without restarting it.
  const live = useRef({ samples, running, reduced });
  live.current = { samples, running, reduced };
  const arrival = useRef(performance.now());
  const redraw = useRef<(() => void) | null>(null);
  const last = samples.at(-1)?.t;
  useEffect(() => {
    arrival.current = performance.now();
  }, [last]);

  useEffect(() => {
    const el = canvas.current;
    const box = wrap.current;
    if (!el || !box) return;
    const ctx = el.getContext("2d");
    if (!ctx) return;
    let colors = readColors(box);
    let w = 0;
    let raf = 0;
    let stopped = false;

    const size = () => {
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      w = Math.max(120, Math.floor(box.clientWidth));
      el.width = Math.floor(w * dpr);
      el.height = Math.floor(H * dpr);
      el.style.width = `${w}px`;
      el.style.height = `${H}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    const draw = () => {
      const { samples: s, running: on, reduced: calm } = live.current;
      const now = performance.now();
      ctx.clearRect(0, 0, w, H);
      // Grid: four hairlines, the bottom one is the zero line.
      ctx.lineWidth = 1;
      for (let i = 0; i < 4; i++) {
        const y = Math.round(PAD + (i / 3) * (H - 2 * PAD)) + 0.5;
        ctx.strokeStyle = alpha(colors.grid, i === 3 ? 1 : 0.6);
        ctx.setLineDash(i === 3 ? [] : [2, 5]);
        ctx.beginPath();
        ctx.moveTo(0, y);
        ctx.lineTo(w, y);
        ctx.stroke();
      }
      ctx.setLineDash([]);
      if (!on || s.length === 0) return;

      // The right edge is "now"; between two readings the trace keeps gliding at the speed of time.
      const edge = calm ? s[s.length - 1]!.t : now;
      const p = trace(s, edge, w, H, PAD);
      if (p.points.length < 2 || !p.head) return;

      // Area under the trace, then the line.
      const grad = ctx.createLinearGradient(0, PAD, 0, H - PAD);
      grad.addColorStop(0, alpha(colors.line, 0.28));
      grad.addColorStop(1, alpha(colors.line, 0));
      ctx.beginPath();
      p.points.forEach(([x, y], i) => (i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y)));
      ctx.lineTo(p.head[0], H - PAD);
      ctx.lineTo(p.points[0]![0], H - PAD);
      ctx.closePath();
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.beginPath();
      p.points.forEach(([x, y], i) => (i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y)));
      ctx.strokeStyle = colors.line;
      ctx.lineWidth = 2;
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      ctx.stroke();

      // Share ticks: a short mark at the top of the plot where a share was found.
      ctx.strokeStyle = alpha(colors.tick, 0.85);
      ctx.lineWidth = 1.5;
      for (const t of shareTicks(s)) {
        const x = ((t - (edge - WINDOW_MS)) / WINDOW_MS) * w;
        if (x < 0 || x > w) continue;
        ctx.beginPath();
        ctx.moveTo(x, 3);
        ctx.lineTo(x, 11);
        ctx.stroke();
      }

      // The head: a dot, and (with motion) a ring that widens and fades once per reading.
      const [hx, hy] = p.head;
      if (!calm) {
        const age = Math.min(1, (now - arrival.current) / 1100);
        const ease = 1 - (1 - age) ** 3;
        ctx.beginPath();
        ctx.arc(hx, hy, 4 + ease * 14, 0, Math.PI * 2);
        ctx.strokeStyle = alpha(colors.line, 0.55 * (1 - age));
        ctx.lineWidth = 1.5;
        ctx.stroke();
      } else {
        ctx.beginPath();
        ctx.arc(hx, hy, 8, 0, Math.PI * 2);
        ctx.strokeStyle = alpha(colors.line, 0.4);
        ctx.lineWidth = 1.5;
        ctx.stroke();
      }
      ctx.beginPath();
      ctx.arc(hx, hy, 4, 0, Math.PI * 2);
      ctx.fillStyle = colors.line;
      ctx.fill();
    };

    redraw.current = draw;
    // Thirty pictures a second are enough for a trace: the rest of the machine belongs to the miner.
    let drawn = 0;
    const frame = (now = 0) => {
      if (stopped) return;
      if (now - drawn > 30) {
        drawn = now;
        draw();
      }
      raf = requestAnimationFrame(frame);
    };

    size();
    const resize = new ResizeObserver(() => {
      size();
      draw();
    });
    resize.observe(box);
    // A theme change re-reads the colours.
    const themes = new MutationObserver(() => {
      colors = readColors(box);
      draw();
    });
    themes.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    if (reduced) draw();
    else frame();
    return () => {
      stopped = true;
      cancelAnimationFrame(raf);
      redraw.current = null;
      resize.disconnect();
      themes.disconnect();
    };
  }, [reduced]);

  // With reduced motion there is no frame loop: a new reading redraws once.
  useEffect(() => {
    if (reduced) redraw.current?.();
  }, [reduced, samples, running]);

  const parts = rateParts(rate);
  return (
    <div className="dk-beat" ref={wrap} data-running={running || undefined}>
      <div className="dk-beat__head">
        <div className="dk-beat__figure">
          <p className="dk-beat__label">
            Hashrate
          </p>
          <p className="dk-beat__value" data-unknown={parts === null || undefined} data-testid="rate">
            {parts ? (
              <>
                <span className="dk-beat__num">{parts.figure}</span>
                <span className="dk-beat__unit">{parts.unit}</span>
              </>
            ) : (
              <>
                <span className="dk-beat__num" aria-hidden="true">
                  {"—"}
                </span>
                <span className="swn-sr">{running ? "Measuring" : "Not mining"}</span>
              </>
            )}
          </p>
        </div>
        <ul className="dk-beat__legend" aria-label="Legend">
          <li>
            <span className="dk-beat__key dk-beat__key--line" aria-hidden="true" />
            Attempts per second
          </li>
          <li>
            <span className="dk-beat__key dk-beat__key--tick" aria-hidden="true" />
            Share found{sharesTotal > 0 ? ` (${sharesTotal.toLocaleString("en-US")} this session)` : ""}
          </li>
        </ul>
      </div>
      <canvas ref={canvas} className="dk-beat__canvas" role="img" aria-label={describeTrace(samples, running)} height={H} />
      <div className="dk-beat__axis" aria-hidden="true">
        <span>90 s ago</span>
        <span>now</span>
      </div>
      {!running ? <p className="dk-beat__idle">The trace starts when mining does.</p> : null}
    </div>
  );
}
