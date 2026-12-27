"use client";
// The model of one table: its steps, its skill, its learning curve across the closed windows and the blocks that trained it.
import Link from "next/link";

import { Hash } from "@swanomaly/ui/components";

import { famClass } from "@/lib/activity";
import { brierText, closesAtOf, curveOf, decimal, feedRows, firstClose, percentText, skillNumber, skillSentence, stepsSource } from "@/lib/ai";
import { figure } from "@/lib/format";

import { useAiLive } from "./ai-live";
import { Count } from "./ai-motion";
import { ErrorBars, SkillCurve, SkillGauge } from "./ai-parts";
import { RelTime } from "./RelTime";

export function AiModelPanel({ tableId, code }: { tableId: number; code: string }) {
  const { ai, history, steps, blocks, tip } = useAiLive();
  if (!ai) {
    return (
      <section className="card" aria-labelledby="aim-h">
        <h2 id="aim-h" className="t-h2">
          AI model
        </h2>
        <p className="ex-unknown">Unavailable: the API did not answer.</p>
      </section>
    );
  }
  const m = ai.models.find((x) => x.table_id === tableId);
  if (!m) {
    return (
      <section className="card" aria-labelledby="aim-h">
        <h2 id="aim-h" className="t-h2">
          AI model
        </h2>
        <p className="card-note">This table has no AI model on this chain, so its blocks train nothing.</p>
      </section>
    );
  }
  const size = ai.window_blocks;
  const curve = curveOf(m, history, size);
  const closed = skillNumber(m.last_frozen);
  const open = skillNumber(m.open_window);
  const shown = closed !== null ? m.last_frozen : open !== null ? m.open_window : null;
  const all = feedRows(blocks, new Map(ai.models.map((x) => [x.table_id, steps(x.table_id) ?? x.version] as const)), ai.training_start_height, 100);
  const mine = all.filter((r) => r.tableId === tableId && r.step !== null).slice(0, 6);
  const at = new Map(blocks.map((b) => [b.height, b.timestamp] as const));
  const waiting = closed === null && open === null;
  const toStart = tip !== null && tip < ai.training_start_height ? ai.training_start_height : null;
  return (
    <div className={`ai-panel ${famClass(tableId)}`}>
      <section className="card ai-panel__main" aria-labelledby="aim-h">
        <div className="card-head">
          <div>
            <h2 id="aim-h" className="t-h2">
              AI model of {code}
            </h2>
            <p className="card-note">
              {m.training_only ? "Every node trains it as it applies each block of the chain, and it is" : "It trains on every block won on this table, and is"} graded against its own constant guess every {figure(size)} blocks.
            </p>
          </div>
        </div>
        <div className="ai-panel__top">
          <div className="ai-panel__steps">
            <p className="ai-card__label">Training steps</p>
            <p className="ai-panel__count">
              <Count value={steps(tableId)} intro={false} />
            </p>
            <p className="ai-card__note">
              {stepsSource(m.training_only)} {figure(m.k)} examples each.
            </p>
          </div>
          <div className="ai-panel__gauge">
            <p className="ai-card__label">Skill against its constant guess</p>
            <SkillGauge
              closed={closed}
              open={open}
              label={closed === null ? (open === null ? `${code}: not graded yet` : `${code}: skill ${percentText(open)} in the open window, no window closed yet`) : `${code}: skill ${percentText(closed)} in its last closed window`}
            />
            <p className="ai-card__sentence">
              {closed !== null && m.last_frozen
                ? `Window ${figure(m.last_frozen.window)} closed at ${percentText(closed)}. ${skillSentence(closed)}`
                : open !== null && m.open_window
                  ? `Window ${figure(m.open_window.window)} is open: ${percentText(open)} so far.`
                  : toStart !== null
                    ? `Training starts at block ${figure(toStart)}.`
                    : `Waiting for the first window: it closes at block ${figure(firstClose(ai))}.`}
            </p>
          </div>
        </div>
        {shown && decimal(shown.brier) !== null && decimal(shown.baseline_brier) !== null ? (
          <div className="ai-panel__err">
            <p className="ai-card__label">Error (Brier) in window {figure(shown.window)}, lower is better</p>
            <ErrorBars
              model={decimal(shown.brier)}
              base={decimal(shown.baseline_brier)}
              label={`${code}: model error ${brierText(shown.brier)}, constant guess error ${brierText(shown.baseline_brier)}`}
            />
          </div>
        ) : null}
        <dl className="facts ai-panel__facts">
          <div>
            <dt>Task version</dt>
            <dd>{m.task_version}</dd>
          </div>
          <div>
            <dt>Runs per block</dt>
            <dd>
              {figure(m.k)} to train, {figure(m.h)} held out
            </dd>
          </div>
          <div>
            <dt>Model hash</dt>
            <dd>
              <Hash value={m.model_hash} kind="hash" />
            </dd>
          </div>
        </dl>
      </section>
      <section className="card ai-panel__curve" aria-labelledby="ai-curve-h">
        <div className="card-head">
          <div>
            <h2 id="ai-curve-h" className="t-h2">
              Learning curve
            </h2>
            <p className="card-note">Skill in each closed window. The middle line is the constant guess: above it the model is better than the guess.</p>
          </div>
        </div>
        {curve.length === 0 ? (
          <div className="ai-empty">
            <svg viewBox="0 0 300 52" className="ai-curve" role="img" aria-label="An empty curve">
              <line className="ai-curve__zero" x1="0" x2="300" y1="26" y2="26" />
              <circle className="ai-curve__ghost" cx="150" cy="26" r="4" />
            </svg>
            <p className="card-note">
              {waiting
                ? `The first point appears when window ${figure(Math.floor(ai.first_scored_height / size))} closes, at block ${figure(firstClose(ai))}.`
                : "The first point appears when the open window closes."}
            </p>
          </div>
        ) : (
          <>
            <SkillCurve tall points={curve} label={`${code}: skill in ${curve.length} closed window${curve.length === 1 ? "" : "s"}`} />
            <details className="ai-panel__table">
              <summary>Read the same values as a table</summary>
              <div className="swn-table__scroll" tabIndex={0} role="region" aria-label="Closed windows of this model, scrollable">
                <table className="swn-table__table">
                  <caption className="swn-sr">Closed windows of {code}</caption>
                  <thead>
                    <tr>
                      <th scope="col">Window</th>
                      <th scope="col" data-numeric>
                        Closed at block
                      </th>
                      <th scope="col" data-numeric>
                        Skill
                      </th>
                      <th scope="col" data-numeric>
                        Model error
                      </th>
                      <th scope="col" data-numeric>
                        Guess error
                      </th>
                      <th scope="col" data-numeric>
                        Graded runs
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {[...curve].reverse().map((p) => (
                      <tr key={p.window}>
                        <th scope="row">{figure(p.window)}</th>
                        <td data-numeric>{figure(closesAtOf(p.window, size))}</td>
                        <td data-numeric>{percentText(p.skill)}</td>
                        <td data-numeric>{p.model === null ? "-" : p.model.toFixed(4)}</td>
                        <td data-numeric>{p.baseline === null ? "-" : p.baseline.toFixed(4)}</td>
                        <td data-numeric>{figure(p.runs)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </details>
          </>
        )}
        {history === null ? <p className="ai-section__fine">The chain keeps only the last closed window of each model; older ones are listed only when the API records them.</p> : null}
      </section>
      <section className="card ai-panel__feed" aria-labelledby="ai-mine-h">
        <div className="card-head">
          <div>
            <h2 id="ai-mine-h" className="t-h2">
              Latest lessons
            </h2>
            <p className="card-note">{m.training_only ? "No block is won here: every block of the chain is one training step." : "The latest blocks won here, each one a training step."}</p>
          </div>
        </div>
        {m.training_only ? null : mine.length === 0 ? (
          <p className="card-note">This table has won none of the blocks the page holds yet.</p>
        ) : (
          <ol className="ai-feed">
            {mine.map((r) => (
              <li key={r.height} className="ai-feed__row">
                <Link href={`/block/${r.height}`} className="ai-feed__link">
                  <span className="ai-feed__block t-num">{figure(r.height)}</span>
                  <span className="ai-feed__what">
                    training step <span className="t-num">{figure(r.step ?? 0)}</span>
                  </span>
                  {at.get(r.height) !== undefined ? (
                    <span className="ai-feed__time t-muted">
                      <RelTime timestamp={at.get(r.height) ?? 0} />
                    </span>
                  ) : null}
                </Link>
              </li>
            ))}
          </ol>
        )}
      </section>
    </div>
  );
}
