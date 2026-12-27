"use client";
// The head of the AI page: what happens, in one breath, beside the window ring that fills block by block, and the figures that move.

import { shared } from "@/lib/ai";
import { figure } from "@/lib/format";

import { useAiLive } from "./ai-live";
import { Count } from "./ai-motion";
import { WindowRing } from "./ai-parts";
import { LoadError } from "@/components/Phase";

export function AiHero() {
  const { ai, clock, closing, net, models, steps, tip } = useAiLive();
  const size = ai?.window_blocks ?? 720;
  const total = models.reduce((n, m) => n + (steps(m.table_id) ?? m.version), 0);
  const graded = models.filter((m) => (m.last_frozen?.scored_runs ?? 0) > 0).length;
  const testnet = net !== null && net !== "mainnet";
  const unmined = models.some((m) => m.training_only);
  return (
    <>
      <header className="ai-hero">
        <div className="ai-hero__copy">
          <p className="t-eyebrow">
            {unmined ? "Trained with every block" : "Trained by the miners"}
            {testnet ? <span className="ai-nettag"> {net} data</span> : null}
          </p>
          <h1 className="t-headline ai-hero__title">
            Every block trains a model.
            <br />
            Every {figure(size)} blocks, it takes an exam.
          </h1>
          <p className="t-lead">
            Each block is won on one science table, and that block also teaches the small AI model of the table. Every node recomputes the lesson, so anyone can check it. Then, every {figure(size)} blocks, each model is graded on runs and records it never trained on,
            against a constant guess that ignores the question.
            {unmined ? " A model marked as not mined belongs to no block a miner works on: every node trains it as it applies each block." : ""}
          </p>
          <p className="ai-hero__fine">
            A measurement only: the grade changes nothing that is accepted or paid, and it confirms nothing.
            {testnet ? ` You are looking at ${net} data: the ${net} has its own tables.` : ""}
          </p>
        </div>
        {ai && clock ? (
          <div className="ai-hero__stage">
            <WindowRing
              progress={clock.progress}
              pulse={closing}
              label={`Window ${figure(clock.closed)}: ${figure(clock.done)} of ${figure(clock.of)} blocks done`}
            >
              <span className="ai-ring__eyebrow">Window</span>
              <span className="ai-ring__n">{figure(clock.closed)}</span>
              <span className="ai-ring__sub">
                <span className="t-num">{figure(clock.done)}</span> of {figure(clock.of)} blocks
              </span>
              <span className="ai-ring__sub ai-ring__sub--soft">
                closes at block <span className="t-num">{figure(clock.closesAt)}</span>
              </span>
            </WindowRing>
            <p className="ai-hero__status" role="status" aria-live="polite">
              {closing ? `Window ${figure(clock.closed - 1)} has just closed and was graded.` : `${figure(clock.left)} blocks until the next grade.`}
            </p>
          </div>
        ) : null}
      </header>
      {ai ? (
        <>
          <section className="ai-figures" aria-label="The models at a glance">
            <div className="ai-fig">
              <p className="ai-fig__label">Models learning</p>
              <p className="ai-fig__n">
                <Count value={models.length} />
              </p>
              <p className="ai-fig__note">One per table, none ranked above another.</p>
            </div>
            <div className="ai-fig ai-fig--live">
              <p className="ai-fig__label">Training steps</p>
              <p className="ai-fig__n">
                <Count value={total} />
              </p>
              <p className="ai-fig__note">One per block on the table that won it, and one on each training-only model.</p>
            </div>
            <div className="ai-fig">
              <p className="ai-fig__label">Windows closed</p>
              <p className="ai-fig__n">
                <Count value={clock?.closed ?? null} />
              </p>
              <p className="ai-fig__note">Each one graded every model that trained in it.</p>
            </div>
            <div className="ai-fig">
              <p className="ai-fig__label">Models graded</p>
              <p className="ai-fig__n">
                <Count value={graded} />
                <span className="ai-fig__of"> of {figure(models.length)}</span>
              </p>
              <p className="ai-fig__note">{graded === 0 ? "Waiting for the first closed window." : "With a closed window that held graded runs."}</p>
            </div>
          </section>
          <AiBeats size={size} k={shared(models.map((m) => m.k))} h={shared(models.map((m) => m.h))} tip={tip} start={ai.training_start_height} />
        </>
      ) : (
        <LoadError title="The AI figures did not load" headingLevel={2}>
          The explorer could not reach the public API. Nothing is shown rather than a guess. Reload the page to try again.
        </LoadError>
      )}
    </>
  );
}

function AiBeats({ size, k, h, tip, start }: { size: number; k: number | null; h: number | null; tip: number | null; start: number }) {
  const waiting = tip !== null && tip < start && start < Number.MAX_SAFE_INTEGER;
  return (
    <ol className="ai-beats" aria-label="How a model is trained and graded">
      <li className="ai-beat">
        <span className="ai-beat__n" aria-hidden="true">
          1
        </span>
        <h2 className="ai-beat__h">Train</h2>
        <p>
          The table that wins a block trains its own model on {k === null ? "a fixed number of" : figure(k)} runs or records. They are picked by the hash of
          the block before, so the miner cannot choose them. Full nodes compute the step; mining software does not.{waiting ? ` Training starts at block ${figure(start)}.` : ""}
        </p>
      </li>
      <li className="ai-beat">
        <span className="ai-beat__n" aria-hidden="true">
          2
        </span>
        <h2 className="ai-beat__h">Hold out</h2>
        <p>
          Before it learns, the model is tested on {h === null ? "a few" : figure(h)} runs or records picked by the hash of a block at least {figure(size)} blocks old.
          No training step has ever used them.
        </p>
      </li>
      <li className="ai-beat">
        <span className="ai-beat__n" aria-hidden="true">
          3
        </span>
        <h2 className="ai-beat__h">Grade</h2>
        <p>
          The scores of {figure(size)} blocks are added up, frozen and published. The model is compared only with a constant guess, never with another table.
        </p>
      </li>
    </ol>
  );
}
