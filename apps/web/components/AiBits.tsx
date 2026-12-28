// The pieces that explain and show the AI: the way a window is graded, the live progress of the windows and the board of the models. Server components: nothing here needs a script,
// and every figure is read from the API or is a fixed rule of the chain. A diagram that is only an illustration says so.
import type { Ai } from "@swanomaly/sdk";

import { Windows, WindowProgress } from "@/components/Drawings";
import { ModelBadge, SkillMeter } from "@/components/ModelBits";
import { Tick } from "@/components/Tick";
import { aiProgress, modelSentence, modelView } from "@/lib/ai";
import { GROUP_SHORT, groupOfTable } from "@/lib/scene";
import { MAINNET, MINED_TABLES, TRAINING_ONLY_TASKS } from "@/lib/site";

const n = (x: number) => x.toLocaleString("en-US");

// ---- How a window is graded ----------------------------------------------------------------------------

/** The timeline of the first windows and the way one window is read. An illustration: it carries no result. */
export function AiWindows() {
  const W = MAINNET.windowBlocks;
  return (
    <figure className="aiw">
      <div className="aiw-scroll" tabIndex={0} role="region" aria-label="Timeline of the windows (scrolls sideways on a narrow screen)">
        <Windows blocks={W} />
      </div>
      <figcaption>
        Each window, the chain adds up the model&rsquo;s error and the error of a constant guess (always the same answer, the base rate) on records the model never
        trained on. The skill is one minus the first over the second. Above zero, the model beat the guess. At zero or below, it did not.
      </figcaption>
    </figure>
  );
}

// ---- Progress to the first window ------------------------------------------------------------------

/** The live strip: where the chain stands on the way to its first graded window, and how many models are scored. Unknown is written as unknown. */
export function AiPulse({ ai }: { ai: Ai | null }) {
  const p = aiProgress(ai, MAINNET.windowBlocks);
  const fill = p.firstClose && p.height !== null ? Math.min(1, p.height / p.firstClose) : 0;
  const steps = ai ? ai.models.reduce((s, m) => s + m.version, 0) : null;
  return (
    <div className="aip">
      <dl className="aip-figs">
        <div>
          <dt>Chain height</dt>
          <dd>
            <Tick value={p.height} className="fig" />
          </dd>
        </div>
        <div>
          <dt>Models in training</dt>
          <dd>
            <Tick value={ai ? p.models : null} className="fig" />
          </dd>
        </div>
        <div>
          <dt>Training steps taken</dt>
          <dd>
            <Tick value={steps} className="fig" />
            <span className="fig-note">all models together</span>
          </dd>
        </div>
        <div>
          <dt>{p.state === "scored" ? "Models scored" : "First window closes in"}</dt>
          <dd>
            <Tick value={p.state === "scored" ? p.modelsScored : p.blocksToFirstClose} className="fig" />
            <span className="fig-note">{p.state === "scored" ? `of ${p.models}` : p.state === "unknown" ? "read from the API" : "blocks"}</span>
          </dd>
        </div>
      </dl>
      <div className={`aip-bar${p.state === "unknown" ? " is-unknown" : ""}`}>
        <WindowProgress part={p.state === "unknown" ? null : fill} />
        <p className="aip-note">
          {p.state === "unknown"
            ? "The public API does not answer from here, so no figure is shown rather than a guess."
            : p.state === "scored"
              ? `Scoring started at block ${n(p.firstScored ?? 0)}. A new window closes every ${n(p.windowBlocks)} blocks.`
              : `Training began at the genesis. Scoring starts at block ${n(p.firstScored ?? 0)}, and the first window closes at block ${n(p.firstClose ?? 0)}.`}
        </p>
      </div>
    </div>
  );
}

// ---- The board of the models -------------------------------------------------------------------

/** One row for each training task, the simulations in the draw then the training-only one: its drawing, its model's state and, once a window is closed, the skill against the constant guess. */
export function ModelBoard({ ai }: { ai: Ai | null }) {
  return (
    <div className="mboard">
      <ul className="mrows" role="list">
        {[...MINED_TABLES, ...TRAINING_ONLY_TASKS].map((t) => {
          const g = groupOfTable(t.id);
          const v = modelView(t.code, t.id, ai);
          return (
            <li key={t.code} className={`mrow fam-${g ?? "none"}`}>
              <div className="mrow-id">
                <div>
                  <p className="mrow-code">
                    {t.code} <span className="mrow-fam">{g ? GROUP_SHORT[g] : ""}</span>
                  </p>
                  <p className="mrow-name">{t.name}</p>
                  {TRAINING_ONLY_TASKS.some((x) => x.id === t.id) ? <p className="text-14">Training only, never mined</p> : null}
                </div>
              </div>
              <div className="mrow-state">
                <ModelBadge view={v} />
                <SkillMeter view={v} />
                <p className="mrow-sentence">{modelSentence(v)}</p>
              </div>
              <p className="mrow-steps">
                <span>Steps trained</span>
                <strong>{v.steps === null ? "Unknown" : n(v.steps)}</strong>
              </p>
            </li>
          );
        })}
      </ul>
      <p className="mboard-note">On each track, the middle mark is the constant guess. A bar to its right means the model did better than the guess, a bar to its left means it did not. An empty track means no window has closed with scored records.</p>
    </div>
  );
}
