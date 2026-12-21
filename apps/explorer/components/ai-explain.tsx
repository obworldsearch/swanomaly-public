// The explanations of the AI page, written once and rendered on the server: how a grade is computed (with the real figures of one model
// when a window has closed), what the grade does not say, and the layer of real-data tasks with their reserves and their credits.
import Link from "next/link";

import type { AiModel } from "@swanomaly/sdk";

import { famClass } from "@/lib/activity";
import { decimal, percentText, skillNumber } from "@/lib/ai";
import { BORROWED_TASKS, LAUNCH_LEARNS, SHARED_RESERVES } from "@/lib/ai-tables";
import { figure } from "@/lib/format";

/** The model whose real figures illustrate the formula: the first by table code that has a closed window with graded runs. */
export function exampleOf(models: readonly AiModel[]): AiModel | null {
  return [...models].sort((a, b) => a.code.localeCompare(b.code, "en", { numeric: true })).find((m) => skillNumber(m.last_frozen) !== null) ?? null;
}

export function AiHow({ size, example, net }: { size: number; example: AiModel | null; net: string | null }) {
  const w = example?.last_frozen ?? null;
  const skill = skillNumber(w);
  const model = decimal(w?.brier);
  const base = decimal(w?.baseline_brier);
  return (
    <section className="ai-section" aria-labelledby="ai-how-h">
      <div className="ai-section__head">
        <h2 id="ai-how-h" className="t-h2">
          How the grade is computed
        </h2>
        <p className="ai-section__lede">Four steps, the same for every model, recomputed by every node.</p>
      </div>
      <ol className="ai-how">
        <li className="ai-how__step">
          <span className="ai-how__n" aria-hidden="true">
            1
          </span>
          <h3>Pick runs the model has never seen</h3>
          <p>
            Each block picks a few runs or records with the hash of a block at least {figure(size)} blocks old. No training step has ever used them.
          </p>
        </li>
        <li className="ai-how__step">
          <span className="ai-how__n" aria-hidden="true">
            2
          </span>
          <h3>Ask the model, then the constant guess</h3>
          <p>
            For each run the model gives a probability that the event happens. The constant guess gives one fixed probability every time, whatever the
            inputs{net === "mainnet" ? ": the share of positive cases in the training file" : ""}.
          </p>
        </li>
        <li className="ai-how__step">
          <span className="ai-how__n" aria-hidden="true">
            3
          </span>
          <h3>Measure the error of each</h3>
          <p>
            The error is the average of the squared gap between the probability and what happened (1 if it happened, 0 if not). This is the Brier score:
            0 is perfect, and lower is better.
          </p>
        </li>
        <li className="ai-how__step">
          <span className="ai-how__n" aria-hidden="true">
            4
          </span>
          <h3>Freeze it every {figure(size)} blocks</h3>
          <p>
            The skill is 1 minus the model&apos;s error divided by the guess&apos;s error. Above 0 the model beats the guess; 0 is level; below 0 it does worse.
            The window is then frozen in the chain&apos;s state.
          </p>
        </li>
      </ol>
      <div className="ai-formula" data-state={skill === null ? "waiting" : "live"}>
        <p className="ai-formula__eyebrow">
          {skill === null || !example || !w ? "A worked example appears with the first closed window" : `Worked example: ${example.code}, window ${figure(w.window)}`}
        </p>
        {skill === null || !example || !w || model === null || base === null ? (
          <p className="ai-formula__line">
            skill = 1 <span className="ai-formula__op">-</span> <span className="ai-formula__x">model error</span> <span className="ai-formula__op">/</span>{" "}
            <span className="ai-formula__x">guess error</span>
          </p>
        ) : (
          <>
            <p className="ai-formula__line">
              skill = 1 <span className="ai-formula__op">-</span> <span className="t-num">{w.brier}</span> <span className="ai-formula__op">/</span>{" "}
              <span className="t-num">{w.baseline_brier}</span> <span className="ai-formula__op">=</span>{" "}
              <strong className="ai-formula__res t-num">{percentText(skill)}</strong>
            </p>
            <p className="ai-formula__note">
              On {figure(w.scored_runs)} graded runs, the model&apos;s error was {w.brier} and the constant guess&apos;s was {w.baseline_brier}. These are the figures the chain froze for that window.
            </p>
          </>
        )}
      </div>
    </section>
  );
}

export function AiReserves() {
  return (
    <section className="ai-section" aria-labelledby="ai-res-h">
      <div className="ai-section__head">
        <h2 id="ai-res-h" className="t-h2">
          What a grade does not say
        </h2>
        <p className="ai-section__lede">A score is easy to over-read. These are the limits, stated before anyone asks.</p>
      </div>
      <ul className="ai-reserves">
        {SHARED_RESERVES.map((r) => (
          <li key={r}>{r}</li>
        ))}
      </ul>
    </section>
  );
}

export function AiRealData({ net }: { net: string | null }) {
  const others = LAUNCH_LEARNS.filter((t) => !BORROWED_TASKS.some((b) => b.code === t.code));
  return (
    <section className="ai-section ai-real" aria-labelledby="ai-real-h">
      <div className="ai-section__head">
        <p className="t-eyebrow">A separate layer</p>
        <h2 id="ai-real-h" className="t-h2">
          Models that learn from real records
        </h2>
        <p className="ai-section__lede">
          On the mainnet the seven models do not learn from simulations: each one learns a small question from a public file of real records, fixed at the genesis.
          Three of them carry a task that is not the physics of the table that hosts them, so their reserves are written out in full. None of it finds anything or claims anything.
          {net !== null && net !== "mainnet" ? ` The ${net} has its own tables: this section describes the mainnet's.` : ""}
        </p>
      </div>
      <ul className="ai-borrowed" role="list">
        {BORROWED_TASKS.map((b) => (
          <li key={b.code} className={`ai-borrowed__card ${famClass(b.id)}`}>
            <p className="ai-borrowed__host">
              <Link href={`/tables/${b.code}`} className="fchip">
                <code>{b.code}</code>
              </Link>
              <span className="ai-tag">Real-data task</span>
            </p>
            <h3 className="ai-borrowed__name">{b.name}</h3>
            <p className="ai-borrowed__predicts">{b.predicts}</p>
            <p className="ai-borrowed__not">{b.notThis}</p>
            <p className="ai-card__label">Reserves</p>
            <ul className="ai-reserves ai-reserves--tight">
              {b.reserves.map((r) => (
                <li key={r}>{r}</li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
      <h3 className="ai-minor-h">The other four</h3>
      <ul className="ai-others" role="list">
        {others.map((t) => (
          <li key={t.code} className={famClass(t.id)}>
            <Link href={`/tables/${t.code}`} className="fchip">
              <code>{t.code}</code>
            </Link>
            <span>{t.learns}</span>
          </li>
        ))}
      </ul>
      <h3 className="ai-minor-h">Data credits</h3>
      <ul className="ai-credits">
        {LAUNCH_LEARNS.map((t) => (
          <li key={t.code}>
            <strong>{t.code}.</strong> {t.credit}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** What one mainnet table's model learns from, with the reserves of its task when it borrows a host table, and its data credit. */
export function AiTableLearns({ code, net }: { code: string; net: string | null }) {
  const learns = LAUNCH_LEARNS.find((t) => t.code === code);
  const borrowed = BORROWED_TASKS.find((t) => t.code === code);
  if (net !== "mainnet" || !learns) return null;
  return (
    <section className="card ai-learns" aria-labelledby="ai-learns-h">
      <div className="card-head">
        <div>
          <h2 id="ai-learns-h" className="t-h2">
            What the model learns
          </h2>
          {borrowed ? <p className="card-note">A real-data task that this table hosts. It is separate from the physics of the table.</p> : null}
        </div>
        {borrowed ? <span className="ai-tag">Real-data task</span> : null}
      </div>
      <p className="ai-learns__line">{borrowed ? borrowed.predicts : learns.learns}</p>
      {borrowed ? (
        <>
          <p className="ai-borrowed__not">{borrowed.notThis}</p>
          <p className="ai-card__label">Reserves</p>
          <ul className="ai-reserves ai-reserves--tight">
            {borrowed.reserves.map((r) => (
              <li key={r}>{r}</li>
            ))}
          </ul>
        </>
      ) : null}
      <p className="ai-learns__credit">{learns.credit}</p>
    </section>
  );
}
