// The pieces of the AI view: the seven-table ribbon, the training lattice, the window ring, the skill gauge, the two error bars and the
// trend of closed windows. Each draws only what ai-view.ts computed, each has a text alternative, and none moves unless something
// real happened (a training step arrived, a value changed). Reduced motion: the same pieces, still.
import { useMemo } from "react";

import { useTween } from "@swanomaly/ui/react";

import { GAUGE_MIN, type WindowProgress, formatScore, gaugePosition, scoreValue, skillVerdict, VERDICT_TEXT } from "./ai-view.ts";
import { useReducedMotion } from "./hooks.ts";
import type { TableEntry } from "./table-set.ts";
import { familyColor } from "./table-view.ts";

const famStyle = (group: TableEntry["group"]) => (group ? { ["--fam" as string]: familyColor(group) } : undefined);

/** The tables that are drawn, one block in seven on the mainnet, with the one being mined lit in its family colour. */
export function TableRibbon({ tables, current, label }: { tables: readonly TableEntry[]; current: number | null; label: string }) {
  if (tables.length === 0) return null;
  return (
    <ol className="dk-ribbon" aria-label={label} style={{ ["--n" as string]: tables.length }}>
      {tables.map((t) => (
        <li key={t.id} className="dk-ribbon__item" data-current={current === t.id || undefined} aria-current={current === t.id ? "true" : undefined} style={famStyle(t.group)}>
          <span className="dk-ribbon__bar" aria-hidden="true" />
          <span className="dk-ribbon__code">{t.code}</span>
          <span className="dk-ribbon__name">{t.name}</span>
          {current === t.id ? <span className="swn-sr">, mining now</span> : null}
        </li>
      ))}
    </ol>
  );
}

const LAYERS = [4, 6, 6, 3] as const;
const LW = 320;
const LH = 168;

/**
 * A small model drawn as layers of nodes. It does not move on its own: when `pulse` changes (a training step arrived) a wave of light runs
 * through the layers once. Decorative; the figures beside it say everything it shows.
 */
export function ModelLattice({ pulse, group }: { pulse: number; group: TableEntry["group"] }) {
  const geometry = useMemo(() => {
    const xs = LAYERS.map((_, i) => 36 + (i * (LW - 72)) / (LAYERS.length - 1));
    const nodes = LAYERS.flatMap((n, l) => Array.from({ length: n }, (_, k) => ({ l, k, x: xs[l]!, y: 22 + ((k + 0.5) * (LH - 44)) / n })));
    const edges: Array<{ a: number; b: number; l: number }> = [];
    let offset = 0;
    for (let l = 0; l < LAYERS.length - 1; l++) {
      const here = LAYERS[l]!;
      const next = LAYERS[l + 1]!;
      for (let i = 0; i < here; i++) for (let j = 0; j < next; j++) if ((i * 7 + j * 3 + l) % 3 !== 0) edges.push({ a: offset + i, b: offset + here + j, l });
      offset += here;
    }
    return { nodes, edges };
  }, []);
  return (
    <svg className="dk-lattice" viewBox={`0 0 ${LW} ${LH}`} role="presentation" aria-hidden="true" focusable="false" style={famStyle(group)}>
      <g className="dk-lattice__edges">
        {geometry.edges.map((e, i) => {
          const a = geometry.nodes[e.a]!;
          const b = geometry.nodes[e.b]!;
          return <line key={i} x1={a.x} y1={a.y} x2={b.x} y2={b.y} />;
        })}
      </g>
      <g key={pulse} className="dk-lattice__nodes" data-wave={pulse > 0 || undefined}>
        {geometry.nodes.map((n) => (
          <circle key={`${n.l}-${n.k}`} cx={n.x} cy={n.y} r={n.l === 3 ? 6 : 5} style={{ animationDelay: `${n.l * 160 + n.k * 30}ms` }} />
        ))}
      </g>
    </svg>
  );
}

/** The training steps of a model: a figure that counts up when a step arrives. */
export function StepsFigure({ steps }: { steps: number }) {
  const shown = useTween(steps, 800);
  return (
    <p className="dk-steps-fig">
      <span className="dk-steps-fig__num tabular" data-testid="ai-steps">
        {shown.toLocaleString("en-US")}
      </span>
      <span className="dk-steps-fig__unit">training steps</span>
    </p>
  );
}

/** Where the chain is in its scoring window: a ring that fills as blocks arrive and closes with the window. */
export function WindowRing({ progress, size = 132 }: { progress: WindowProgress; size?: number }) {
  const r = 52;
  const c = 2 * Math.PI * r;
  return (
    <figure className="dk-ring" style={{ inlineSize: size }}>
      <svg viewBox="0 0 120 120" width={size} height={size} role="img" aria-label={`Window ${progress.window.toLocaleString("en-US")}: block ${progress.inWindow.toLocaleString("en-US")} of ${progress.of.toLocaleString("en-US")}`}>
        <circle cx="60" cy="60" r={r} className="dk-ring__track" />
        <circle cx="60" cy="60" r={r} className="dk-ring__fill" strokeDasharray={c} strokeDashoffset={c * (1 - progress.fraction)} transform="rotate(-90 60 60)" />
        <text x="60" y="59" textAnchor="middle" className="dk-ring__num tabular">
          {progress.inWindow.toLocaleString("en-US")}
        </text>
        <text x="60" y="78" textAnchor="middle" className="dk-ring__of">
          of {progress.of.toLocaleString("en-US")}
        </text>
      </svg>
      <figcaption className="dk-ring__cap">
        Window {progress.window.toLocaleString("en-US")}
        <span>{progress.left.toLocaleString("en-US")} blocks until it closes</span>
      </figcaption>
    </figure>
  );
}

const TICKS = [-0.5, 0, 0.5, 1] as const;

/**
 * The skill of a model against the constant guess. The guess sits at 0; a mark to the right of it is better than the guess, to the left is
 * worse. `skill` is the API's text; null draws an empty track with no mark (never a mark at 0).
 */
export function SkillGauge({ skill }: { skill: string | null }) {
  const value = scoreValue(skill);
  const verdict = skillVerdict(skill);
  const at = value === null ? null : gaugePosition(value);
  const zero = gaugePosition(0);
  const off = value !== null && (value < GAUGE_MIN || value > 1);
  return (
    <div className="dk-gauge" data-verdict={verdict ?? "none"}>
      <div className="dk-gauge__track" aria-hidden="true">
        <span className="dk-gauge__below" style={{ inlineSize: `${zero * 100}%` }} />
        <span className="dk-gauge__above" style={{ insetInlineStart: `${zero * 100}%`, inlineSize: `${(1 - zero) * 100}%` }} />
        <span className="dk-gauge__zero" style={{ insetInlineStart: `${zero * 100}%` }} />
        {at !== null ? <span className="dk-gauge__mark" style={{ insetInlineStart: `${at * 100}%` }} /> : null}
      </div>
      <div className="dk-gauge__ticks" aria-hidden="true">
        {TICKS.map((t) => (
          <span key={t} style={{ insetInlineStart: `${gaugePosition(t) * 100}%` }}>
            {t > 0 ? `+${t}` : t}
          </span>
        ))}
      </div>
      <p className="dk-gauge__read">
        {value === null ? (
          <>
            <span className="dk-gauge__figure" data-unknown="">
              <span aria-hidden="true">{"—"}</span>
              <span className="swn-sr">No score yet</span>
            </span>
            <span className="dk-gauge__verdict">Waiting for a score</span>
          </>
        ) : (
          <>
            <span className="dk-gauge__figure tabular" data-testid="ai-skill">
              {formatScore(skill)}
            </span>
            <span className="dk-gauge__verdict">{verdict ? VERDICT_TEXT[verdict] : ""}</span>
          </>
        )}
      </p>
      {off ? <p className="dk-gauge__note">The mark sits on the edge of the scale: the score is beyond it.</p> : null}
    </div>
  );
}

/** The two mean squared errors of the same held-out runs: the model's and the constant guess's. Lower is better. */
export function BrierBars({ brier, baseline }: { brier: string | null; baseline: string | null }) {
  const a = scoreValue(brier);
  const b = scoreValue(baseline);
  if (a === null || b === null) return null;
  const max = Math.max(a, b, Number.MIN_VALUE);
  const row = (label: string, raw: string | null, v: number, kind: string) => (
    <div className="dk-bars__row" data-kind={kind}>
      <dt>{label}</dt>
      <dd>
        <span className="dk-bars__bar" aria-hidden="true">
          <span style={{ inlineSize: `${Math.max(2, (v / max) * 100)}%` }} />
        </span>
        <span className="dk-bars__value tabular">{raw}</span>
      </dd>
    </div>
  );
  return (
    <dl className="dk-bars" aria-label="Mean squared error on the held-out runs, lower is better">
      {row("The model", brier, a, "model")}
      {row("A constant guess", baseline, b, "guess")}
    </dl>
  );
}

/** The skill of each closed window, oldest first. One point is shown as a single mark; none draws nothing. */
export function SkillTrend({ series }: { series: ReadonlyArray<{ window: number; skill: number }> }) {
  const w = 280;
  const h = 72;
  const pad = 8;
  if (series.length === 0) return null;
  const lo = Math.min(0, ...series.map((s) => s.skill)) - 0.05;
  const hi = Math.max(0.1, ...series.map((s) => s.skill)) + 0.05;
  const x = (i: number) => (series.length === 1 ? w / 2 : pad + (i * (w - 2 * pad)) / (series.length - 1));
  const y = (v: number) => pad + ((hi - v) / (hi - lo)) * (h - 2 * pad);
  const points = series.map((s, i) => [x(i), y(s.skill)] as const);
  const path = points.map(([px, py], i) => `${i === 0 ? "M" : "L"}${px.toFixed(1)} ${py.toFixed(1)}`).join(" ");
  const label = `Skill of the last ${series.length} closed window${series.length === 1 ? "" : "s"}: ${series.map((s) => `window ${s.window} ${formatScore(String(s.skill)) ?? ""}`).join(", ")}`;
  return (
    <svg className="dk-trend" viewBox={`0 0 ${w} ${h}`} role="img" aria-label={label}>
      <line x1="0" x2={w} y1={y(0)} y2={y(0)} className="dk-trend__zero" />
      {series.length > 1 ? <path d={path} className="dk-trend__line" /> : null}
      {points.map(([px, py], i) => (
        <circle key={series[i]!.window} cx={px} cy={py} r={i === points.length - 1 ? 4.5 : 3} className="dk-trend__dot" data-last={i === points.length - 1 || undefined} />
      ))}
    </svg>
  );
}

/** A thin progress bar toward the close of the window, for the dashboard card. */
export function WindowBar({ progress }: { progress: WindowProgress }) {
  const reduced = useReducedMotion();
  return (
    <div className="dk-wbar" role="img" aria-label={`Window ${progress.window.toLocaleString("en-US")}: block ${progress.inWindow.toLocaleString("en-US")} of ${progress.of.toLocaleString("en-US")}`} data-still={reduced || undefined}>
      <span style={{ inlineSize: `${progress.fraction * 100}%` }} />
    </div>
  );
}
