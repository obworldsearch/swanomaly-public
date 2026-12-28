"use client";
// The tables as living cards: family colour, share of the draw, blocks won lately, and the model each table trains. The numbers that
// move (blocks won, training steps) come from the same live source as the AI page.
import Link from "next/link";

import { Badge } from "@swanomaly/ui/components";
import { FAMILY_NAMES } from "@swanomaly/ui";
import type { Table } from "@swanomaly/sdk";

import { famClass } from "@/lib/activity";
import { drawShare, percentText, skillNumber } from "@/lib/ai";
import { borrowedOf, learnsOf } from "@/lib/ai-tables";
import { figure } from "@/lib/format";

import { useAiLive } from "./ai-live";
import { Count } from "./ai-motion";

export function TablesBoard({ registry }: { registry: readonly Table[] }) {
  const { ai, models, steps, blocks, net } = useAiLive();
  const active = registry.filter((t) => t.status === "active");
  const weights = active.map((t) => t.weight + t.sponsored_weight);
  const ordered = [...registry].sort((a, b) => (a.status === "active" ? 0 : 1) - (b.status === "active" ? 0 : 1) || a.code.localeCompare(b.code, "en", { numeric: true }));
  const window = blocks.filter((b) => b.height > 0).length;
  const total = weights.reduce((n, x) => n + x, 0);
  let at = 0;
  const segs = active.map((t) => {
    const w = t.weight + t.sponsored_weight;
    const seg = { t, x: total > 0 ? (at / total) * 100 : 0, w: total > 0 ? (w / total) * 100 : 0 };
    at += w;
    return seg;
  });
  const tiles = (
    <ul className="ai-tables" role="list">
      {ordered.map((t) => {
        const w = t.weight + t.sponsored_weight;
        const share = t.status === "active" ? drawShare(w, weights) : null;
        const m = models.find((x) => x.table_id === t.table_id);
        const closed = m ? skillNumber(m.last_frozen) : null;
        const open = m ? skillNumber(m.open_window) : null;
        const skill = closed ?? open;
        const won = blocks.filter((b) => b.table_id === t.table_id).length;
        const learns = net === "mainnet" ? learnsOf(t.code) : undefined;
        const borrowed = net === "mainnet" ? borrowedOf(t.code) : undefined;
        return (
          <li key={`${t.table_id}-${t.version}`}>
            <article className={`ai-tile ${famClass(t.table_id)}`} aria-labelledby={`tt-${t.table_id}`}>
              <header className="ai-card__head">
                <Link href={`/tables/${t.code}`} className="fchip">
                  <code>{t.code}</code>
                </Link>
                <span className="ai-tile__badges">
                  {borrowed ? <span className="ai-tag">Real-data task</span> : null}
                  <Badge tone={t.status === "active" ? "success" : "neutral"} dot>
                    {t.status}
                  </Badge>
                </span>
              </header>
              <h2 className="ai-card__name" id={`tt-${t.table_id}`}>
                <Link href={`/tables/${t.code}`}>{t.name}</Link>
              </h2>
              <p className="ai-tile__family">{FAMILY_NAMES[t.family] ?? t.family}</p>
              {learns ? <p className="ai-card__learns">{learns.learns}</p> : null}
              <dl className="ai-tile__stats">
                <div>
                  <dt>Draw share</dt>
                  <dd className="t-num">{share === null ? "-" : `${(share * 100).toFixed(1)} %`}</dd>
                </div>
                <div>
                  <dt>Won in the last {figure(window)}</dt>
                  <dd className="t-num">{window > 0 ? figure(won) : "-"}</dd>
                </div>
                <div>
                  <dt>Training steps</dt>
                  <dd className="t-num">{m ? <Count value={steps(t.table_id)} intro={false} /> : "No model"}</dd>
                </div>
                <div>
                  <dt>{closed !== null ? "Skill, last window" : open !== null ? "Skill, open window" : "Skill"}</dt>
                  <dd className="t-num">{m ? (skill === null ? (ai ? "Waiting" : "-") : percentText(skill)) : "-"}</dd>
                </div>
              </dl>
              <Link href={`/tables/${t.code}`} className="ex-link">
                Open {t.code}
              </Link>
            </article>
          </li>
        );
      })}
    </ul>
  );
  return (
    <>
      {total > 0 ? (
        <section className="ai-draw" aria-labelledby="ai-draw-h">
          <h2 id="ai-draw-h" className="t-h3">
            Share of the draw
          </h2>
          <svg className="ai-draw__bar" viewBox="0 0 100 6" preserveAspectRatio="none" role="img" aria-label={`Share of the draw of each active table: ${segs.filter((s) => s.w > 0).map((s) => `${s.t.code} ${s.w.toFixed(1)} %`).join(", ")}`}>
            {segs.map((s) => (
              <g key={s.t.table_id} className={famClass(s.t.table_id)}>
                <rect className="ai-draw__seg" x={s.x} y="0" width={s.w} height="6" />
                <line className="ai-draw__gap" x1={s.x} x2={s.x} y1="0" y2="6" vectorEffect="non-scaling-stroke" />
              </g>
            ))}
          </svg>
          <ul className="ai-draw__legend" role="list">
            {segs.filter((s) => s.w > 0).map((s) => (
              <li key={s.t.table_id} className={famClass(s.t.table_id)}>
                <span className="fchip">
                  <code>{s.t.code}</code>
                </span>
                <span className="t-num">{s.w.toFixed(1)} %</span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {tiles}
    </>
  );
}
