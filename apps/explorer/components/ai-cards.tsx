"use client";
// One living card per model: its family colour, its training steps (they rise as blocks arrive), its skill against its own constant guess
// as a gauge, and its error next to the guess's error. The cards are in the order of the table codes, never of the scores.
import Link from "next/link";

import type { AiModel } from "@swanomaly/sdk";

import { famClass } from "@/lib/activity";
import {
  brierText,
  closesAtOf,
  curveOf,
  decimal,
  firstClose,
  percentText,
  skillNumber,
  skillSentence,
  stepsSource,
} from "@/lib/ai";
import { borrowedOf, learnsOf } from "@/lib/ai-tables";
import { figure } from "@/lib/format";

import { useAiLive } from "./ai-live";
import { Count } from "./ai-motion";
import { ErrorBars, SkillCurve, SkillGauge } from "./ai-parts";

export function AiCards() {
  const { models } = useAiLive();
  if (models.length === 0) return null;
  return (
    <ul className="ai-cards" role="list">
      {models.map((m) => (
        <li key={m.table_id}>
          <AiCard model={m} />
        </li>
      ))}
      <li>
        <AiLegend />
      </li>
    </ul>
  );
}

function AiLegend() {
  return (
    <article className="ai-card ai-legend" aria-labelledby="ai-legend-h">
      <h3 className="ai-card__name" id="ai-legend-h">
        How to read a card
      </h3>
      <ul className="ai-legend__list">
        <li>
          <svg className="ai-legend__glyph" viewBox="0 0 26 22" aria-hidden="true">
            <rect className="ai-legend__zone" x="0" y="8" width="26" height="6" rx="3" />
            <circle className="ai-legend__mark" cx="17" cy="11" r="6" />
          </svg>
          <span>The filled marker is the skill in the last closed window.</span>
        </li>
        <li>
          <svg className="ai-legend__glyph" viewBox="0 0 26 22" aria-hidden="true">
            <rect className="ai-legend__zone" x="0" y="8" width="26" height="6" rx="3" />
            <circle className="ai-legend__ring" cx="9" cy="11" r="5" />
          </svg>
          <span>The open ring is the window being filled now. It can still move.</span>
        </li>
        <li>
          <svg className="ai-legend__glyph" viewBox="0 0 26 22" aria-hidden="true">
            <rect className="ai-legend__zone" x="0" y="8" width="26" height="6" rx="3" />
            <line className="ai-legend__line" x1="13" x2="13" y1="2" y2="20" />
          </svg>
          <span>The line in the middle is the constant guess. To its right the model beats the guess; to its left it does worse.</span>
        </li>
        <li>
          <svg className="ai-legend__glyph" viewBox="0 0 26 22" aria-hidden="true">
            <path className="ai-legend__line" d="M3 16 L9 11 L14 13 L23 4" fill="none" />
          </svg>
          <span>Training steps rise by one for every block won on the table.</span>
        </li>
      </ul>
      <p className="ai-card__note">The cards follow the order of the table codes. No table is ranked above another: each model is compared with its own guess only.</p>
    </article>
  );
}

export function AiCard({ model: m }: { model: AiModel }) {
  const { ai, history, tables, net, steps, tip } = useAiLive();
  if (!ai) return null;
  const meta = tables.get(m.table_id);
  const code = m.code || meta?.code || String(m.table_id);
  const mainnet = net === "mainnet";
  const learns = mainnet ? learnsOf(code) : undefined;
  const borrowed = mainnet ? borrowedOf(code) : undefined;
  const closedSkill = skillNumber(m.last_frozen);
  const openSkill = skillNumber(m.open_window);
  const phase = closedSkill !== null ? "graded" : openSkill !== null ? "open" : "waiting";
  const curve = curveOf(m, history, ai.window_blocks);
  const shownWindow = m.last_frozen && closedSkill !== null ? m.last_frozen : m.open_window;
  const model = decimal(shownWindow?.brier);
  const base = decimal(shownWindow?.baseline_brier);
  const toStart = tip !== null && tip < ai.training_start_height ? ai.training_start_height : null;
  const first = firstClose(ai);
  const sentence =
    phase === "graded" && m.last_frozen && closedSkill !== null
      ? `Window ${figure(m.last_frozen.window)} closed at ${percentText(closedSkill)}. ${skillSentence(closedSkill)} ${figure(m.last_frozen.scored_runs)} graded runs.`
      : phase === "open" && m.open_window && openSkill !== null
        ? `Window ${figure(m.open_window.window)} is open: ${percentText(openSkill)} on ${figure(m.open_window.scored_runs)} graded runs so far. It closes at block ${figure(closesAtOf(m.open_window.window, ai.window_blocks))}.`
        : toStart !== null
          ? `Training starts at block ${figure(toStart)}.`
          : `Waiting for the first window. Grading starts at block ${figure(ai.first_scored_height)}; the first window closes at block ${figure(first)}.`;
  const openLine =
    phase === "graded" && m.open_window && openSkill !== null
      ? `Window ${figure(m.open_window.window)}, open: ${percentText(openSkill)} on ${figure(m.open_window.scored_runs)} runs.`
      : null;
  return (
    <article className={`ai-card ${famClass(m.table_id)}`} data-phase={phase} aria-labelledby={`aic-${m.table_id}`}>
      <header className="ai-card__head">
        <Link href={`/tables/${code}`} className="fchip">
          <code>{code}</code>
        </Link>
        {borrowed ? <span className="ai-tag">Real-data task</span> : null}
      </header>
      <h3 className="ai-card__name" id={`aic-${m.table_id}`}>
        {meta?.name ?? code}
      </h3>
      {learns ? <p className="ai-card__learns">{learns.learns}</p> : <p className="ai-card__learns ai-card__learns--none">Model of the table {code}.</p>}
      <div className="ai-card__steps">
        <div>
          <p className="ai-card__label">Training steps</p>
          <p className="ai-card__count">
            <Count value={steps(m.table_id)} intro={false} />
          </p>
        </div>
        <p className="ai-card__note">
          {stepsSource(m.training_only)} {figure(m.k)} examples each.
        </p>
      </div>
      <div className="ai-card__grade">
        <p className="ai-card__label">Skill against its own constant guess</p>
        <SkillGauge
          closed={closedSkill}
          open={openSkill}
          label={
            closedSkill === null
              ? openSkill === null
                ? `${code}: not graded yet`
                : `${code}: skill ${percentText(openSkill)} in the open window, no window closed yet`
              : `${code}: skill ${percentText(closedSkill)} in its last closed window${openSkill === null ? "" : `, ${percentText(openSkill)} in the open one`}`
          }
        />
        <p className="ai-card__sentence">{sentence}</p>
        {openLine ? <p className="ai-card__open">{openLine}</p> : null}
      </div>
      {model !== null && base !== null ? (
        <div className="ai-card__err">
          <p className="ai-card__label">Error (Brier), lower is better</p>
          <ErrorBars model={model} base={base} label={`${code}: model error ${brierText(shownWindow?.brier)}, constant guess error ${brierText(shownWindow?.baseline_brier)}`} />
        </div>
      ) : null}
      {curve.length > 0 ? (
        <div className="ai-card__curve">
          <p className="ai-card__label">Skill by closed window</p>
          <SkillCurve points={curve} label={`${code}: skill in ${curve.length} closed window${curve.length === 1 ? "" : "s"}`} />
        </div>
      ) : null}
      <footer className="ai-card__foot">
        <Link href={`/tables/${code}`} className="ex-link">
          See the learning curve of {code}
        </Link>
      </footer>
    </article>
  );
}
