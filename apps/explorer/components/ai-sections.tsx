"use client";
// The moving sections of the AI page: the windows as a timeline, the latest training steps, and each model against its own constant guess.
import Link from "next/link";
import { useEffect, useRef } from "react";

import { famClass } from "@/lib/activity";
import { curveOf, errorShare, firstClose, skillNumber, windowSummaries } from "@/lib/ai";
import { figure } from "@/lib/format";

import { useAiLive } from "./ai-live";
import { SkillCurve } from "./ai-parts";
import { RelTime } from "./RelTime";

export function AiTimeline() {
  const { ai, history, models, clock, closing } = useAiLive();
  if (!ai || !clock) return null;
  const size = ai.window_blocks;
  const closed = windowSummaries(models, history, size);
  const first = firstClose(ai);
  const firstWindow = Math.floor(ai.first_scored_height / size);
  const idle = clock.closed < firstWindow ? clock.closed : firstWindow;
  const cutoff = history?.recorded_from_height ?? null;
  const pct = Math.round(clock.progress * 1000) / 10;
  return (
    <section className="ai-section" aria-labelledby="ai-tl-h">
      <div className="ai-section__head">
        <h2 id="ai-tl-h" className="t-h2">
          The windows
        </h2>
        <p className="ai-section__lede">A window is {figure(size)} blocks. When it closes, every model&apos;s score is frozen and published.</p>
      </div>
      <ol className="ai-tl">
        <li className="ai-tl__item ai-tl__item--open" data-closing={closing || undefined}>
          <span className="ai-tl__dot" aria-hidden="true" />
          <div>
            <p className="ai-tl__title">
              Window {figure(clock.closed)} <span className="ai-tl__state">{clock.closed < firstWindow ? "filling now, before grading starts" : "filling now"}</span>
            </p>
            <svg className="ai-tl__bar" viewBox="0 0 100 4" preserveAspectRatio="none" role="img" aria-label={`${pct} % of the window is done`}>
              <rect className="ai-tl__track" x="0" y="0" width="100" height="4" rx="2" />
              <rect className="ai-tl__fill" x="0" y="0" width={Math.max(1.2, clock.progress * 100)} height="4" rx="2" />
            </svg>
            <p className="ai-tl__text">
              <span className="t-num">{figure(clock.done)}</span> of {figure(size)} blocks. It closes at block <span className="t-num">{figure(clock.closesAt)}</span>, in{" "}
              <span className="t-num">{figure(clock.left)}</span> blocks.
            </p>
          </div>
        </li>
        {closed.slice(0, 8).map((w) => (
          <li key={w.window} className="ai-tl__item">
            <span className="ai-tl__dot ai-tl__dot--done" aria-hidden="true" />
            <div>
              <p className="ai-tl__title">
                Window {figure(w.window)} <span className="ai-tl__state">closed at block {figure(w.closesAt)}</span>
              </p>
              <p className="ai-tl__text">
                {figure(w.graded)} of {figure(models.length)} models graded. {figure(w.above)} of them {w.above === 1 ? "has" : "have"} an error lower than {w.above === 1 ? "its" : "their"} own
                constant guess.
              </p>
            </div>
          </li>
        ))}
        {closed.length === 0 ? (
          <li className="ai-tl__item ai-tl__item--wait">
            <span className="ai-tl__dot ai-tl__dot--wait" aria-hidden="true" />
            <div>
              <p className="ai-tl__title">
                No window has been graded yet <span className="ai-tl__state">first grade at block {figure(first)}</span>
              </p>
              <p className="ai-tl__text">
                Grading needs a block {figure(size)} blocks old to draw from, so it starts at block {figure(ai.first_scored_height)}. The window that holds that block is the first
                one to be graded.
              </p>
            </div>
          </li>
        ) : null}
        {idle > 0 ? (
          <li className="ai-tl__item ai-tl__item--quiet">
            <span className="ai-tl__dot ai-tl__dot--quiet" aria-hidden="true" />
            <div>
              <p className="ai-tl__title">
                {idle === 1 ? "Window 0" : `Windows 0 to ${figure(idle - 1)}`} <span className="ai-tl__state">before grading started</span>
              </p>
              <p className="ai-tl__text">Nothing could be graded there: grading starts at block {figure(ai.first_scored_height)}.</p>
            </div>
          </li>
        ) : null}
      </ol>
      <p className="ai-section__fine">
        {history === null
          ? "The chain itself keeps only the last closed window of each model, so this list shows what the explorer can read now."
          : cutoff !== null && cutoff > 0
            ? `Windows are listed from the moment the API began recording them, at block ${figure(cutoff)}. Earlier ones are not in the record.`
            : "Every closed window is listed, from the first one."}
      </p>
    </section>
  );
}

export function AiFeed() {
  const { feed, blocks, tables, ai } = useAiLive();
  const seen = useRef<Set<number> | null>(null);
  const rows = feed;
  const fresh = new Set<number>();
  if (seen.current) for (const r of rows) if (!seen.current.has(r.height)) fresh.add(r.height);
  useEffect(() => {
    seen.current = new Set(rows.map((r) => r.height));
  }, [rows]);
  const at = new Map(blocks.map((b) => [b.height, b.timestamp] as const));
  return (
    <section className="ai-section" aria-labelledby="ai-feed-h">
      <div className="ai-section__head">
        <h2 id="ai-feed-h" className="t-h2">
          Training, block by block
        </h2>
        <p className="ai-section__lede">Each new block is one lesson for the model of the table that won it, and one for each training-only model.</p>
      </div>
      {rows.length === 0 ? (
        <p className="ex-unknown">No block has arrived yet.</p>
      ) : (
        <ol className="ai-feed" aria-label="Latest training steps">
          {rows.map((r) => {
            const t = tables.get(r.tableId);
            const ts = at.get(r.height);
            return (
              <li key={r.height} className={`ai-feed__row ${famClass(r.tableId)}`} data-new={fresh.has(r.height) || undefined}>
                <Link href={`/block/${r.height}`} className="ai-feed__link">
                  <span className="ai-feed__block t-num">{figure(r.height)}</span>
                  <span className="fchip">
                    <code>{t?.code ?? r.tableId}</code>
                  </span>
                  <span className="ai-feed__what">
                    {r.step === null ? (ai && r.height < ai.training_start_height ? "before training started" : "no model on this table") : (
                      <>
                        training step <span className="t-num">{figure(r.step)}</span>
                      </>
                    )}
                  </span>
                  {ts !== undefined ? (
                    <span className="ai-feed__time t-muted">
                      <RelTime timestamp={ts} />
                    </span>
                  ) : null}
                </Link>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}

/** Each model's error as a share of its own constant guess's error. One scale per row: the rows are not to be ranked. */
export function AiCompare() {
  const { ai, history, models, tables } = useAiLive();
  if (!ai || models.length === 0) return null;
  return (
    <section className="ai-section" aria-labelledby="ai-cmp-h">
      <div className="ai-section__head">
        <h2 id="ai-cmp-h" className="t-h2">
          Each model against its own guess
        </h2>
        <p className="ai-section__lede">
          Every bar is read on its own: the model&apos;s error as a share of the error of the constant guess for the same table. 100 % is level with the guess, less is better.
          The tasks differ from table to table, so a shorter bar on one row does not make that table smarter than another.
        </p>
      </div>
      <ul className="ai-cmp" role="list">
        {models.map((m) => {
          const code = m.code || String(m.table_id);
          const w = skillNumber(m.last_frozen) !== null ? m.last_frozen : skillNumber(m.open_window) !== null ? m.open_window : null;
          const share = errorShare(w);
          const curve = curveOf(m, history, ai.window_blocks);
          const pctShare = share === null ? null : Math.round(share * 1000) / 10;
          return (
            <li key={m.table_id} className={`ai-cmp__row ${famClass(m.table_id)}`}>
              <Link href={`/tables/${code}`} className="fchip ai-cmp__code">
                <code>{code}</code>
              </Link>
              <span className="ai-cmp__name">{tables.get(m.table_id)?.name ?? ""}</span>
              {pctShare === null ? (
                <span className="ai-cmp__wait">Waiting for the first window</span>
              ) : (
                <>
                  <svg className="ai-cmp__bar" viewBox="0 0 200 10" role="img" aria-label={`${code}: error is ${pctShare} % of its constant guess`}>
                    <rect className="ai-cmp__track" x="0" y="1" width="200" height="8" rx="4" />
                    <rect className="ai-cmp__fill" x="0" y="1" width={Math.max(3, Math.min(1.5, share ?? 0) * 100 * (200 / 150))} height="8" rx="4" />
                    <line className="ai-cmp__one" x1={100 * (200 / 150)} x2={100 * (200 / 150)} y1="0" y2="10" />
                  </svg>
                  <span className="ai-cmp__val t-num">{pctShare.toFixed(1)} %</span>
                </>
              )}
              <span className="ai-cmp__spark">
                {curve.length > 1 ? <SkillCurve points={curve} label={`${code}: skill over ${curve.length} windows`} /> : null}
              </span>
            </li>
          );
        })}
      </ul>
      <p className="ai-section__fine">
        The bars use the last closed window of each model, or the open one before any window has closed. The scale ends at 150 %; the mark is at 100 %.
        The line at the right is the skill over the closed windows (the middle line is the constant guess).
      </p>
    </section>
  );
}
