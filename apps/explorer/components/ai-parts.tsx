"use client";
// The drawings of the AI pages: a skill gauge, a pair of error bars, a window ring and a skill curve. All SVG with the numbers in
// attributes (the page's CSP forbids inline styles); each drawing says the same thing in words next to it, and the curve is also a table.
import { gaugeAt, percentText, type CurvePoint } from "@/lib/ai";

import { useEased } from "./ai-motion";

const GW = 300;
const MID = GW / 2;

/**
 * Skill against the constant guess on a scale of -100 % to +100 %, the guess at the middle. The filled marker is the last closed window,
 * the open ring the window being filled. A skill past an end stays on the end and the label says so. With nothing graded the track is dashed.
 */
export function SkillGauge({ closed, open, label }: { closed: number | null; open: number | null; label: string }) {
  const c = useEased(closed === null ? null : gaugeAt(closed) * GW);
  const o = useEased(open === null ? null : gaugeAt(open) * GW);
  const graded = closed !== null || open !== null;
  return (
    <svg className="ai-gauge" viewBox={`0 0 ${GW} 62`} role="img" aria-label={label} data-graded={graded || undefined}>
      <rect className="ai-gauge__zone ai-gauge__zone--below" x="0" y="26" width={MID} height="10" rx="5" />
      <rect className="ai-gauge__zone ai-gauge__zone--above" x={MID} y="26" width={MID} height="10" rx="5" />
      {c !== null ? (
        <rect className="ai-gauge__fill" x={Math.min(MID, c)} y="26" width={Math.abs(c - MID)} height="10" rx="5" />
      ) : null}
      {[0.25, 0.75].map((f) => (
        <line key={f} className="ai-gauge__minor" x1={f * GW} x2={f * GW} y1="29" y2="33" />
      ))}
      <line className="ai-gauge__zero" x1={MID} x2={MID} y1="19" y2="43" />
      {o !== null ? <circle className="ai-gauge__open" cx={o} cy="31" r="6" /> : null}
      {c !== null ? (
        <>
          <circle className="ai-gauge__halo" cx={c} cy="31" r="11" />
          <circle className="ai-gauge__mark" cx={c} cy="31" r="7" />
        </>
      ) : null}
      <text className="ai-gauge__tick" x="0" y="58" textAnchor="start">
        -100 %
      </text>
      <text className="ai-gauge__tick ai-gauge__tick--zero" x={MID} y="58" textAnchor="middle">
        constant guess
      </text>
      <text className="ai-gauge__tick" x={GW} y="58" textAnchor="end">
        +100 %
      </text>
      {closed !== null ? (
        <text className="ai-gauge__value" x={Math.min(GW - 2, Math.max(2, c ?? MID))} y="12" textAnchor={(c ?? MID) > GW - 44 ? "end" : (c ?? MID) < 44 ? "start" : "middle"}>
          {percentText(closed)}
          {closed > 1 || closed < -1 ? " (off the scale)" : ""}
        </text>
      ) : null}
    </svg>
  );
}

/** The model's error and its constant guess's error, side by side on one scale: the shorter bar is the better one. */
export function ErrorBars({ model, base, label }: { model: number | null; base: number | null; label: string }) {
  const top = Math.max(model ?? 0, base ?? 0);
  const m = useEased(model !== null && top > 0 ? (model / top) * 100 : null);
  const b = useEased(base !== null && top > 0 ? (base / top) * 100 : null);
  const fmt = (v: number | null) => (v === null ? "-" : v.toFixed(4));
  return (
    <svg className="ai-bars" viewBox="0 0 300 50" role="img" aria-label={label}>
      <text className="ai-bars__name" x="0" y="9">
        Model
      </text>
      <rect className="ai-bars__track" x="0" y="14" width="228" height="8" rx="4" />
      {m !== null ? <rect className="ai-bars__model" x="0" y="14" width={Math.max(3, (m / 100) * 228)} height="8" rx="4" /> : null}
      <text className="ai-bars__val" x="300" y="21" textAnchor="end">
        {fmt(model)}
      </text>
      <text className="ai-bars__name" x="0" y="37">
        Constant guess
      </text>
      <rect className="ai-bars__track" x="0" y="42" width="228" height="8" rx="4" />
      {b !== null ? <rect className="ai-bars__base" x="0" y="42" width={Math.max(3, (b / 100) * 228)} height="8" rx="4" /> : null}
      <text className="ai-bars__val" x="300" y="49" textAnchor="end">
        {fmt(base)}
      </text>
    </svg>
  );
}

const arc = (cx: number, cy: number, r: number, a0: number, a1: number): string => {
  const p = (a: number) => [cx + r * Math.sin(a), cy - r * Math.cos(a)] as const;
  const [x0, y0] = p(a0);
  const [x1, y1] = p(a1);
  return `M ${x0.toFixed(2)} ${y0.toFixed(2)} A ${r} ${r} 0 ${a1 - a0 > Math.PI ? 1 : 0} 1 ${x1.toFixed(2)} ${y1.toFixed(2)}`;
};

/** The window being filled as a ring: one turn is 720 blocks, a tick every 10 blocks. `pulse` runs a ripple when a window has just closed. */
export function WindowRing({ progress, pulse, label, children }: { progress: number; pulse: boolean; label: string; children: React.ReactNode }) {
  const p = useEased(progress, 700) ?? progress;
  const R = 104;
  const ticks = Array.from({ length: 72 }, (_, i) => {
    const a = (i / 72) * Math.PI * 2;
    const inner = i % 6 === 0 ? R - 16 : R - 11;
    return `M ${(130 + inner * Math.sin(a)).toFixed(2)} ${(130 - inner * Math.cos(a)).toFixed(2)} L ${(130 + (R - 5) * Math.sin(a)).toFixed(2)} ${(130 - (R - 5) * Math.cos(a)).toFixed(2)}`;
  }).join(" ");
  const a1 = Math.max(0.001, Math.min(0.9999, p)) * Math.PI * 2;
  const head = [130 + R * Math.sin(a1), 130 - R * Math.cos(a1)] as const;
  return (
    <div className="ai-ring" data-pulse={pulse || undefined}>
      <svg viewBox="0 0 260 260" role="img" aria-label={label}>
        <circle className="ai-ring__ripple" cx="130" cy="130" r={R} />
        <circle className="ai-ring__ripple ai-ring__ripple--late" cx="130" cy="130" r={R} />
        <circle className="ai-ring__track" cx="130" cy="130" r={R} />
        <path className="ai-ring__ticks" d={ticks} />
        {p > 0.001 ? <path className="ai-ring__arc" d={arc(130, 130, R, 0, Math.min(a1, Math.PI * 2 - 0.0001))} /> : null}
        <circle className="ai-ring__head" cx={head[0]} cy={head[1]} r="6" />
      </svg>
      <div className="ai-ring__center">{children}</div>
    </div>
  );
}

/**
 * Skill by closed window of one model, on the scale of -100 % to +100 % with the constant guess as the zero line. The same values are in
 * the table that follows it, so the drawing is never the only way to read them.
 */
export function SkillCurve({ points, label, tall = false }: { points: readonly CurvePoint[]; label: string; tall?: boolean }) {
  const W = tall ? 720 : 300;
  const H = tall ? 260 : 56;
  const padX = tall ? 56 : 30;
  // The scale is symmetric around the constant guess and just wide enough for the data (at least 10 %, in steps of 10 %), and it is printed.
  const reach = Math.max(0.1, Math.ceil(Math.max(...points.map((p) => Math.abs(p.skill))) * 10 - 1e-9) / 10);
  const y = (s: number) => (1 - (Math.min(reach, Math.max(-reach, s)) + reach) / (2 * reach)) * (H - 20) + 10;
  const x = (i: number) => (points.length === 1 ? W / 2 : padX + (i / (points.length - 1)) * (W - padX - 8));
  const line = points.map((p, i) => `${i ? "L" : "M"} ${x(i).toFixed(1)} ${y(p.skill).toFixed(1)}`).join(" ");
  const pct = (v: number) => `${v > 0 ? "+" : ""}${Math.round(v * 100)} %`;
  return (
    <svg className="ai-curve" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={label} data-tall={tall || undefined}>
      <line className="ai-curve__grid" x1={padX - 6} x2={W} y1={y(reach)} y2={y(reach)} />
      <line className="ai-curve__grid" x1={padX - 6} x2={W} y1={y(-reach)} y2={y(-reach)} />
      <line className="ai-curve__zero" x1={padX - 6} x2={W} y1={y(0)} y2={y(0)} />
      <text className="ai-curve__axis" x={padX - 10} y={y(reach) + 4} textAnchor="end">
        {pct(reach)}
      </text>
      <text className="ai-curve__axis" x={padX - 10} y={y(0) + 4} textAnchor="end">
        0
      </text>
      <text className="ai-curve__axis" x={padX - 10} y={y(-reach) + 4} textAnchor="end">
        {pct(-reach)}
      </text>
      {points.length > 1 ? <path className="ai-curve__line" d={line} fill="none" /> : null}
      {points.map((p, i) => (
        <circle key={p.window} className="ai-curve__dot" cx={x(i)} cy={y(p.skill)} r={tall ? 5.5 : 3.5}>
          <title>{`Window ${p.window}: ${percentText(p.skill)} on ${p.runs} runs`}</title>
        </circle>
      ))}
    </svg>
  );
}
