// "The AI the chain trains": the small model of each table, trained one step by every block won on it and scored every 720 blocks on
// held-out records it never trained on, against a constant guess. The screen says what is measured and nothing more: a model that has no
// closed window yet says "waiting for the first window", and a number is never shown for something the API did not give.
import { useState } from "react";

import { Badge, Button, EmptyState, ErrorState, Hash, Icon } from "@swanomaly/ui/components";

import { simOf } from "@swanomaly/ui/stage";

import { BrierBars, ModelLattice, SkillGauge, SkillTrend, StepsFigure, WindowBar, WindowRing } from "./ai-parts.tsx";
import { type AiData, type AiModel, type Contribution, contributionByTable, contributionText, formatScore, gaugePosition, modelOf, scoreValue, phaseOf, phaseSentence, scoredCount, skillSeries, skillVerdict, windowProgress } from "./ai-view.ts";
import { Glyph } from "./glyphs.tsx";
import { usePulse } from "./hooks.ts";
import { LAUNCH_TABLES, MINED_COUNT, TASK_LABEL, countWord, launchTable, trainingTask } from "./launch-tables.ts";
import { useLive } from "./live.tsx";
import { type Screen } from "./status.ts";
import { type TableEntry, modelSet, tableSet } from "./table-set.ts";
import { familyColor } from "./table-view.ts";
import { Card, Loading, Page } from "./ui.tsx";

const famStyle = (t: TableEntry | undefined) => (t?.group ? { ["--fam" as string]: familyColor(t.group) } : undefined);

function SkillLine({ model }: { model: AiModel | null }) {
  const f = model?.last_frozen ?? null;
  const text = formatScore(f?.skill ?? null);
  const verdict = skillVerdict(f?.skill ?? null);
  if (text === null) return <span className="dk-mc__wait">Waiting for the first window</span>;
  return (
    <span className="dk-mc__skill" data-verdict={verdict ?? undefined}>
      <span className="tabular">{text}</span>
      <span className="dk-mc__skill-note">skill</span>
    </span>
  );
}

/** A thin gauge under a card's score: the constant guess is the tick, the mark is the score. Empty while there is no score. */
function MiniGauge({ skill }: { skill: string | null }) {
  const v = scoreValue(skill);
  return (
    <span className="dk-mc__mini" data-empty={v === null || undefined} aria-hidden="true">
      <span className="dk-mc__mini-zero" style={{ insetInlineStart: `${gaugePosition(0) * 100}%` }} />
      {v !== null ? <span className="dk-mc__mini-dot" style={{ insetInlineStart: `${gaugePosition(v) * 100}%` }} /> : null}
    </span>
  );
}

/** One of the models, as a card the person can pick to see it in full. */
function ModelCard({ entry, model, data, mined, contribution, loadedRewards, selected, onPick }: { entry: TableEntry; model: AiModel | null; data: AiData | null; mined: boolean; contribution: Contribution | undefined; loadedRewards: boolean; selected: boolean; onPick: () => void }) {
  return (
    <li>
      <button type="button" className="dk-mc" aria-pressed={selected} onClick={onPick} style={famStyle(entry)} data-mining={mined || undefined}>
        <span className="dk-mc__bar" aria-hidden="true" />
        <span className="dk-mc__top">
          <span className="dk-mc__code">{entry.code}</span>
          {mined ? <Badge tone="live" dot>Mining now</Badge> : null}
        </span>
        <span className="dk-mc__name">{entry.name}</span>
        <span className="dk-mc__figs">
          <span className="dk-mc__steps tabular">{model ? model.version.toLocaleString("en-US") : "—"}</span>
          <span className="dk-mc__unit">{model ? "training steps" : "not reported yet"}</span>
        </span>
        <SkillLine model={model} />
        <MiniGauge skill={model?.last_frozen?.skill ?? null} />
        <span className="dk-mc__yours">{entry.retired ? "paused, left the draw" : entry.trainingOnly ? "training only, never mined" : !loadedRewards ? "\u00a0" : contribution && contribution.blocks > 0 ? `${contribution.blocks.toLocaleString("en-US")}${contribution.atLeast ? "+" : ""} from you` : "none from you yet"}</span>
        <span className="swn-sr">{data && phaseOf(data, model) === "waiting-first-window" ? ", waiting for the first window" : ""}</span>
      </button>
    </li>
  );
}

function ModelHero({ net, entry, model, data, mined, contribution, loadedRewards }: { net: string; entry: TableEntry; model: AiModel | null; data: AiData; mined: boolean; contribution: Contribution | undefined; loadedRewards: boolean }) {
  const pulse = usePulse(model?.version ?? null);
  const phase = phaseOf(data, model);
  const say = phaseSentence(phase, data, model);
  const progress = windowProgress(data.ai.height, data.ai.window_blocks);
  const frozen = model?.last_frozen ?? null;
  const series = skillSeries(data, entry.id);
  // The real-data task of a launch table belongs to the mainnet: the testnet has its own tables, even where an id is shared.
  const launch = net !== "mainnet" ? null : entry.trainingOnly ? trainingTask(entry.id) : launchTable(entry.id);
  return (
    <section className="dk-model" aria-labelledby="dk-model-title" style={famStyle(entry)} data-testid="ai-model">
      <div className="dk-model__head">
        <span className="dk-table__swatch" aria-hidden="true" />
        <div className="dk-model__titles">
          <h2 id="dk-model-title" className="dk-model__title">
            {entry.name}
          </h2>
          <p className="dk-model__code">
            {entry.code} · table {entry.id}
            {model ? ` · task set ${model.task_version}` : ""}
          </p>
        </div>
        {entry.retired ? <Badge>Paused</Badge> : entry.trainingOnly ? <Badge>Training only</Badge> : mined ? <Badge tone="live" dot>You are mining this table</Badge> : <Badge>Another table</Badge>}
      </div>
      <div className="dk-model__grid">
        <div className="dk-model__train">
          <h3 className="dk-model__h">Training</h3>
          <div className="dk-model__lattice">
            <ModelLattice pulse={pulse} group={entry.group} />
          </div>
          {model ? <StepsFigure steps={model.version} /> : <p className="dk-steps-fig"><span className="dk-steps-fig__unit">No model reported for this table yet.</span></p>}
          <p className="dk-model__lead">{entry.retired ? "Its simulation left the draw, so the model gets no lesson now." : entry.trainingOnly ? "One step for every block of the chain. No block is mined on this task." : "One step for every block won on this table."} Every node recomputes each step, so the model is the same everywhere.</p>
          {entry.trainingOnly ? null : (
            <p className="dk-model__yours" data-testid="ai-yours">
              <Glyph name="ai" size={16} /> <span>{contributionText(contribution, loadedRewards)}</span>
            </p>
          )}
          {model ? (
            <dl className="dk-model__facts">
              <div>
                <dt>Model hash</dt>
                <dd>
                  <Hash value={model.model_hash || "unknown"} kind="hash" copyable={Boolean(model.model_hash)} />
                </dd>
              </div>
              <div>
                <dt>Per block</dt>
                <dd>{model.k.toLocaleString("en-US")} training records, {model.h.toLocaleString("en-US")} held-out</dd>
              </div>
            </dl>
          ) : null}
        </div>
        <div className="dk-model__score">
          <h3 className="dk-model__h">Score on records it never trained on</h3>
          <SkillGauge skill={frozen?.skill ?? null} />
          <p className="dk-model__say">
            <strong>{say.title}.</strong> {say.body}
          </p>
          {phase === "scored" && frozen ? <BrierBars brier={frozen.brier} baseline={frozen.baseline_brier} /> : null}
          {series.length > 0 ? (
            <div className="dk-model__trend">
              <p className="dk-model__trend-cap">Skill by closed window{series.length === 1 ? " (the first one)" : ""}</p>
              <SkillTrend series={series} />
            </div>
          ) : null}
          <div className="dk-model__window">
            <WindowRing progress={progress} />
            <p className="dk-model__window-note">
              The model is scored when each window of {data.ai.window_blocks.toLocaleString("en-US")} blocks closes. This is a measurement only: it changes nothing that is accepted or paid.
            </p>
          </div>
        </div>
      </div>
      {launch ? (
        <div className="dk-model__real">
          <p className="dk-model__real-head">
            <Badge icon="layers">{TASK_LABEL[launch.task]}</Badge>
            <span>Data: {launch.source}</span>
          </p>
          <p>
            This model learns {launch.learns}.
          </p>
          {launch.reserve ? <p className="dk-model__reserve">{launch.reserve}</p> : null}
          <p className="dk-model__credit">{launch.credit}</p>
        </div>
      ) : null}
    </section>
  );
}

function Explainer({ only }: { only: readonly TableEntry[] }) {
  const items = [
    { icon: "cube" as const, title: "One block, one training step", body: `When a block is won on a table, the small model of that table takes one step on records of a real public data file. Full nodes compute the step, not your miner, so more miners do not train it faster.${only.length ? ` A training-only task (${only.map((t) => t.code).join(", ")}) is never mined: its model takes a step with every block.` : ""}` },
    { icon: "shield-check" as const, title: "Scored on records it never trained on", body: "Every 720 blocks the model is tested on records kept out of training, and compared with a constant guess. Above 0 beats the guess; 0 is level with it; 1 is perfect." },
    { icon: "info" as const, title: "A measurement, nothing more", body: "The score changes nothing that is accepted or paid. It says how much the model has learned from its table, not what the world will do." },
  ];
  return (
    <section className="dk-explain" aria-label="How to read this">
      {items.map((i) => (
        <article key={i.title} className="dk-explain__item">
          <span className="dk-explain__icon" aria-hidden="true">
            <Icon name={i.icon} size={20} />
          </span>
          <h3>{i.title}</h3>
          <p>{i.body}</p>
        </article>
      ))}
    </section>
  );
}

export function AIScreen() {
  const L = useLive();
  const net = L.state.config.network;
  const data = L.ai;
  const tables = modelSet(net, data);
  const only = tables.filter((t) => t.trainingOnly);
  const title = only.length ? "AI models of the chain" : "AI models of the mined tables";
  const minedId = L.miner.running && L.miner.table ? L.miner.table[0] : null;
  const [picked, setPicked] = useState<number | null>(null);
  const selectedId = picked ?? minedId ?? tables[0]?.id ?? null;
  const entry = tables.find((t) => t.id === selectedId) ?? tables[0];
  const contributions = contributionByTable(L.earnings?.rewards.blocks ?? null);
  const loadedRewards = L.earnings !== null;
  const sub = "Every block advances the small AI model of its table by one step, computed by every full node, not by your miner. This is the model of the table you mine, and how well it predicts records it never trained on.";
  // The loading and error views come before the API has said whether a training-only task exists: they keep the title of the mined tables.
  if (!data && !L.aiError) {
    return (
      <Page title="AI models of the mined tables" subtitle={sub}>
        <Loading label="Reading the models" height={320} />
      </Page>
    );
  }
  if (!data) {
    return (
      <Page title="AI models of the mined tables" subtitle={sub}>
        <ErrorState
          headingLevel={2}
          title="The models are not available right now"
          icon="alert"
          actions={
            <Button variant="secondary" onClick={L.reloadAi}>
              Try again
            </Button>
          }
        >
          The public API of this network did not give the AI models. Mining is not affected: every block still advances its model. Check the connection in Network and pool, then try again.
        </ErrorState>
      </Page>
    );
  }
  if (!entry) {
    return (
      <Page title="AI models of the mined tables" subtitle={sub}>
        <EmptyState title="No model reported yet" icon="info">
          This network has not reported any model yet. They appear here as soon as the public API lists them.
        </EmptyState>
      </Page>
    );
  }
  const scored = scoredCount(data, tables.map((t) => t.id));
  const sim = simOf(entry.id);
  return (
    <Page title={title} subtitle={only.length ? "Every block advances the model of its table and of each training-only task by one step, computed by every full node, not by your miner. Each model shows how well it predicts records it never trained on." : sub} scene={sim.kind === null ? { kind: "haze" } : { kind: "sim", sim: sim.kind, group: sim.group }} sceneKey={`${entry.id}`}>
      <ModelHero net={net} entry={entry} model={modelOf(data, entry.id)} data={data} mined={minedId === entry.id} contribution={contributions?.get(entry.id)} loadedRewards={loadedRewards} />
      <section aria-labelledby="dk-models-title" className="dk-models">
        <div className="dk-section-head">
          <h2 className="dk-section-title" id="dk-models-title">
            {net !== "mainnet" ? `The ${tables.length} models of this ${net}` : tables.length > LAUNCH_TABLES.length ? `The ${countWord(tables.length)} models of the mainnet` : `The ${MINED_COUNT} launch tables`}
          </h2>
          <span className="dk-muted" data-testid="ai-scored">
            {scored === 0 ? "No window has closed yet" : `${scored} of ${tables.length} scored`}
          </span>
        </div>
        <ul className="dk-mcs">
          {tables.map((t) => (
            <ModelCard key={t.id} entry={t} model={modelOf(data, t.id)} data={data} mined={minedId === t.id} contribution={contributions?.get(t.id)} loadedRewards={loadedRewards} selected={t.id === entry.id} onPick={() => setPicked(t.id)} />
          ))}
          {net === "mainnet" ? (
            <li className="dk-mcs__legend">
              <Icon name="layers" size={20} />
              <p className="dk-mcs__legend-title">Equal weight</p>
              <p>
                Each of the {MINED_COUNT} mined tables is drawn one block in {MINED_COUNT}, so on average each of their models gets the same number of training steps.
                {only.map((t) => ` ${t.code} is training only: it is never drawn and its model takes a step with every block.`).join("")}
              </p>
            </li>
          ) : null}
        </ul>
      </section>
      <Explainer only={only} />
      <Card as="div" className="dk-ai-foot">
        <p className="dk-muted">
          The figures come from the public API of the network this app is connected to ({net}). A skill is shown only when a window has closed; until then the model says it is waiting.
        </p>
      </Card>
    </Page>
  );
}

/** The dashboard card: the model of the table being mined in a glance, with a way into the full view. */
export function AiTeaser({ go }: { go: (s: Screen) => void }) {
  const L = useLive();
  const data = L.ai;
  const minedId = L.miner.running && L.miner.table ? L.miner.table[0] : (L.miner.table?.[0] ?? null);
  const tables = tableSet(L.state.config.network, data);
  const entry = tables.find((t) => t.id === minedId) ?? null;
  const model = modelOf(data, entry?.id ?? null);
  const pulse = usePulse(model?.version ?? null);
  const contributions = contributionByTable(L.earnings?.rewards.blocks ?? null);
  const progress = data ? windowProgress(data.ai.height, data.ai.window_blocks) : null;
  const phase = phaseOf(data, model);
  const say = data ? phaseSentence(phase, data, model) : null;
  return (
    <section className="dk-card dk-ai" aria-labelledby="dk-ai-title" style={famStyle(entry ?? undefined)} data-testid="ai-card">
      <div className="dk-card__head">
        <div className="dk-card__titles">
          <h2 className="dk-card__title" id="dk-ai-title">
            AI model of this table
          </h2>
          <p className="dk-card__desc">Each block won on the table, by you or by others, trains its small model by one step. Full nodes compute it.</p>
        </div>
      </div>
      {!data ? (
        <p className="dk-table__empty">{L.aiError ? "The models are not available right now. Mining is not affected." : "Reading the models."}</p>
      ) : !entry ? (
        <p className="dk-table__empty">The model of the table you mine appears here once a table is drawn.</p>
      ) : (
        <div className="dk-ai__body">
          <div className="dk-ai__lattice">
            <ModelLattice pulse={pulse} group={entry.group} />
          </div>
          <div className="dk-ai__text">
            <p className="dk-ai__model">
              <span className="dk-dot" style={{ background: entry.group ? familyColor(entry.group) : undefined }} aria-hidden="true" />
              {entry.name} <span className="dk-ai__code">{entry.code}</span>
            </p>
            {model ? <StepsFigure steps={model.version} /> : <p className="dk-muted">No model reported for this table yet.</p>}
            <p className="dk-ai__yours">{contributionText(contributions?.get(entry.id), L.earnings !== null)}</p>
          </div>
          <div className="dk-ai__score">
            {model ? <SkillLine model={model} /> : null}
            {say ? <p className="dk-muted">{say.title}.</p> : null}
            {progress ? <WindowBar progress={progress} /> : null}
            {progress ? (
              <p className="dk-ai__win">
                Window {progress.window.toLocaleString("en-US")}: block {progress.inWindow.toLocaleString("en-US")} of {progress.of.toLocaleString("en-US")}
              </p>
            ) : null}
          </div>
        </div>
      )}
      <div className="dk-device__foot">
        <Button variant="secondary" size="sm" iconEnd="arrow-right" onClick={() => go("AI")}>
          Open the AI view
        </Button>
      </div>
    </section>
  );
}
