// The pieces that explain and show the AI trained by the miners: the loop of one block (draw, search, replay, train, grade), the way a window
// is graded, the live progress to the first scored window, and the board of the seven models. Server components: nothing here needs a script,
// and every figure is read from the API or is a fixed rule of the chain. A diagram that is only an illustration says so.
import type { Ai } from "@swanomaly/sdk";

import { ModelBadge, SkillMeter } from "@/components/ModelBits";
import { TableGlyph } from "@/components/TableGlyph";
import { Tick } from "@/components/Tick";
import { aiProgress, modelSentence, modelView } from "@/lib/ai";
import { GROUP_SHORT, groupOfTable } from "@/lib/scene";
import { LAUNCH_TABLES, MAINNET, TRAINING_ONLY_TASKS } from "@/lib/site";

const n = (x: number) => x.toLocaleString("en-US");

// ---- The loop of one block ----------------------------------------------------------------------------

const STEPS: ReadonlyArray<{ t: string; d: string; icon: React.ReactNode }> = [
  {
    t: "Draw",
    d: `The chain draws one of the ${LAUNCH_TABLES.length} tables. Every miner works on the same one.`,
    icon: (
      <>
        {Array.from({ length: 7 }, (_, i) => (
          <circle key={i} cx={16 + 10 * Math.cos((i * 2 * Math.PI) / 7 - Math.PI / 2)} cy={16 + 10 * Math.sin((i * 2 * Math.PI) / 7 - Math.PI / 2)} r={i === 2 ? 3.2 : 1.8} className={i === 2 ? "ic-hot" : undefined} />
        ))}
      </>
    ),
  },
  {
    t: "Search",
    d: "Miners run the table's simulation on many nonces. The rarest event that also passes a small hash test wins the block.",
    icon: (
      <>
        <circle cx="14" cy="14" r="7" />
        <path d="M19.5 19.5 L27 27" />
        <path d="M9 14 h3 l2 -4 l2 8 l2 -4 h1" />
      </>
    ),
  },
  {
    t: "Replay",
    d: "Every node runs the winning attempt again, and every paid share. A block counts only if the results match.",
    icon: (
      <>
        <path d="M26 16 a10 10 0 1 1 -3 -7.2" />
        <path d="M24 3 v6 h-6" />
      </>
    ),
  },
  {
    t: "Train",
    d: "Every node takes the same small learning step on that table's real data, and one on the training-only task, in whole numbers. The block commits to both models.",
    icon: (
      <>
        {[7, 16, 25].map((x) =>
          [8, 16, 24].map((y) => <circle key={`${x}-${y}`} cx={x} cy={y} r="2" />),
        )}
        <path d="M9 8 L14 16 M9 16 L14 8 M9 24 L14 16 M18 8 L23 16 M18 16 L23 24 M18 24 L23 16" opacity="0.6" />
      </>
    ),
  },
  {
    t: "Grade",
    d: `Every ${n(MAINNET.windowBlocks)} blocks each model is graded on records it never trained on, against a constant guess. A measurement only.`,
    icon: (
      <>
        <path d="M5 26 H27" />
        <rect x="8" y="12" width="4" height="14" rx="1" />
        <rect x="15" y="8" width="4" height="18" rx="1" />
        <rect x="22" y="16" width="4" height="10" rx="1" />
        <path d="M5 17 H27" strokeDasharray="2 3" />
      </>
    ),
  },
];

/** The five stations of a block. A light runs through them in turn (where motion is allowed); without motion all five stand lit, numbered. */
export function BlockLoop() {
  return (
    <div className="bl">
      <div className="bl-rail" aria-hidden="true">
        <span className="bl-packet" />
      </div>
      <ol className="bl-steps" role="list">
        {STEPS.map((s, i) => (
          <li key={s.t} className={`bl-st bl-st-${i + 1}${s.t === "Grade" ? " is-slow" : ""}`}>
            <span className="bl-ico" aria-hidden="true">
              <svg viewBox="0 0 32 32" width="32" height="32" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" focusable="false">
                {s.icon}
              </svg>
            </span>
            <span className="bl-n" aria-hidden="true">
              {String(i + 1).padStart(2, "0")}
            </span>
            <h3 className="bl-t">{s.t}</h3>
            <p className="bl-d">{s.d}</p>
          </li>
        ))}
      </ol>
    </div>
  );
}

// ---- How a window is graded ----------------------------------------------------------------------------

/** The timeline of the first windows and the way one window is read. An illustration: it carries no result. */
export function AiWindows() {
  const W = MAINNET.windowBlocks;
  const x = (b: number) => 40 + (b / (3 * W)) * 680;
  return (
    <figure className="aiw">
      <div className="aiw-scroll" tabIndex={0} role="region" aria-label="Timeline of the windows (scrolls sideways on a narrow screen)">
      <svg viewBox="0 0 760 250" role="img" aria-label={`Timeline. Blocks 0 to ${n(W - 1)}: training only. From block ${n(W)} on, every ${n(W)} blocks a window closes and the models are graded. Below, a window is read by comparing the model's error with the error of a constant guess.`} focusable="false">
        <rect className="aiw-train" x={x(0)} y="38" width={x(W) - x(0)} height="34" rx="4" />
        <text className="aiw-t" x={x(0) + 10} y="59">
          Training only
        </text>
        {[1, 2].map((k) => (
          <g key={k}>
            <rect className="aiw-win" x={x(k * W) + 2} y="38" width={x(W) - x(0) - 4} height="34" rx="4" />
            <text className="aiw-t" x={x(k * W) + 12} y="59">
              Window {k}
            </text>
            <path className="aiw-flag" d={`M${x((k + 1) * W) - 2} 30 v-18 l12 5 l-12 5`} />
          </g>
        ))}
        <line className="aiw-axis" x1={x(0)} y1="84" x2={x(3 * W)} y2="84" />
        {[0, 1, 2, 3].map((k) => (
          <g key={k}>
            <line className="aiw-axis" x1={x(k * W)} y1="84" x2={x(k * W)} y2="92" />
            <text className="aiw-s" x={x(k * W)} y="108" textAnchor="middle">
              {k === 0 ? "Block 0" : n(k * W)}
            </text>
          </g>
        ))}
        <text className="aiw-s is-quiet" x={x(W) + 10} y="26">
          Scoring starts here
        </text>
        <text className="aiw-s" x={x(2 * W) + 28} y="14">
          A window closes
        </text>

        <text className="aiw-h" x="40" y="146">
          Reading one closed window (an illustration, not a result)
        </text>
        <text className="aiw-s" x="40" y="176">
          Constant guess
        </text>
        <rect className="aiw-bar-base" x="170" y="164" width="400" height="16" rx="4" />
        <text className="aiw-s" x="40" y="206">
          The model
        </text>
        <rect className="aiw-bar-model" x="170" y="194" width="270" height="16" rx="4" />
        <path className="aiw-gap" d="M440 202 H570" />
        <path className="aiw-gap" d="M570 196 v12 M440 196 v12" />
        <text className="aiw-s is-quiet" x="508" y="228" textAnchor="middle">
          the gap is the skill
        </text>
        <text className="aiw-s is-quiet" x="580" y="176">
          error
        </text>
      </svg>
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
        <svg viewBox="0 0 400 18" preserveAspectRatio="none" role="img" aria-label={p.state === "unknown" ? "Progress to the first scored window: unknown" : `Progress to the first scored window: ${Math.round(fill * 100)} percent`} focusable="false">
          <rect className="aip-track" x="0" y="6" width="400" height="6" rx="3" />
          {p.state !== "unknown" ? <rect className="aip-fill" x="0" y="5" width={Math.max(4, fill * 400)} height="8" rx="4" /> : null}
        </svg>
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

// ---- The board of the eight models -------------------------------------------------------------------

/** One row for each training task, the seven mined tables then the training-only one: its drawing, its model's state and, once a window is closed, the skill against the constant guess. */
export function ModelBoard({ ai }: { ai: Ai | null }) {
  return (
    <div className="mboard">
      <ul className="mrows" role="list">
        {[...LAUNCH_TABLES, ...TRAINING_ONLY_TASKS].map((t) => {
          const g = groupOfTable(t.id);
          const v = modelView(t.code, t.id, ai);
          return (
            <li key={t.code} className={`mrow reveal fam-${g ?? "none"}`}>
              <div className="mrow-id">
                <TableGlyph tableId={t.id} className="mrow-glyph" />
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
