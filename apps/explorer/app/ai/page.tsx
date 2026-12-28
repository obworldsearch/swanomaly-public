// The AIs trained by the miners (ADR 0142): every block trains the model of its table and every node recomputes it. Every 720 blocks each
// model is graded on runs it never trained on, against a constant guess. A measurement only: it changes nothing that is accepted or paid.
import type { Metadata } from "next";
import Link from "next/link";

import { EmptyState } from "@swanomaly/ui/components";
import { fetchAiHistory } from "@swanomaly/sdk/ai-history";
import type { AiModel } from "@swanomaly/sdk";
import { simOf } from "@swanomaly/ui/stage/sims";

import { AiHero } from "@/components/ai-hero";
import { AiHow, AiRealData, AiReserves, exampleOf } from "@/components/ai-explain";
import { AiLiveProvider } from "@/components/ai-live";
import { AiCompare, AiFeed, AiTimeline } from "@/components/ai-sections";
import { AiStage } from "@/components/AiStage";
import { DataTable, type Col } from "@/components/DataTable";
import { famClass } from "@/lib/activity";
import { api, publicApiBase, serverFetch } from "@/lib/api";
import { Head, Meter, Stat, Strip } from "@/components/ui";
import { brierText, networkKind, skillNumber, skillText, windowClock } from "@/lib/ai";
import { figure } from "@/lib/format";
import { liteModels, readModels } from "@/lib/models";
import { count, plural, share } from "@/lib/view";

import "@/components/ai.css";

export const metadata: Metadata = {
  title: "AI trained block by block",
  description: "Every block trains the model of its table, computed by every full node; every 720 blocks each model is graded on records or runs it never trained on.",
};
export const dynamic = "force-dynamic";

const COLUMNS: Col<AiModel>[] = [
  {
    id: "table",
    header: "Table",
    cell: (m) => (
      <Link href={`/tables/${m.code}`} className={`fchip ${famClass(m.table_id)}`}>
        <code>{m.code || m.table_id}</code>
      </Link>
    ),
  },
  { id: "steps", header: "Training steps", numeric: true, cell: (m) => figure(m.version) },
  { id: "frozen", header: "Last closed window", numeric: true, cell: (m) => skillText(m.last_frozen) },
  { id: "model", header: "Model error", numeric: true, cell: (m) => brierText(m.last_frozen?.brier) },
  { id: "base", header: "Constant guess error", numeric: true, cell: (m) => brierText(m.last_frozen?.baseline_brier) },
  { id: "open", header: "Open window", numeric: true, cell: (m) => skillText(m.open_window) },
  { id: "runs", header: "Runs graded (open)", numeric: true, cell: (m) => (m.open_window ? figure(m.open_window.scored_runs) : "None yet") },
];

export default async function AiPage() {
  const client = api();
  const base = publicApiBase();
  const [ai, tables, chainId, history, read] = await Promise.all([
    client.ai().catch(() => null),
    client.tables().catch(() => []),
    client
      .network()
      .then((n) => n.node?.chain_id ?? null)
      .catch(() => null),
    fetchAiHistory(process.env.SWANOMALY_API ?? base, serverFetch),
    readModels(),
  ]);
  const net = networkKind(chainId === null ? null : { node: { chain_id: chainId } });
  const sorted = ai ? [...ai.models].sort((a, b) => a.code.localeCompare(b.code, "en", { numeric: true })) : [];
  const lite = read ? liteModels(read, tables) : [];
  const clock = ai ? windowClock(ai.height, ai.window_blocks) : null;
  const first = ai ? Math.floor(ai.first_scored_height / ai.window_blocks) : 0;
  const open = ai && clock && clock.closed >= first ? clock : null;
  const marked = ai?.models.reduce((n, m) => n + (m.open_window?.scored_runs ?? 0), 0) ?? 0;
  const graded = ai?.models.filter((m) => m.last_frozen).length ?? 0;
  return (
    <>
      <AiStage
        models={lite}
        done={open?.done ?? 0}
        window={ai?.window_blocks ?? 720}
        hint={lite.length ? `Real weights at block ${figure(read!.height)}. Pale links raise the answer, blue links lower it. Select a model.${open ? ` The outer ring is the exam: ${open.done} of ${open.of} blocks done.` : ""}` : ""}
      >
        <h1 className="v-h1 is-md">An AI that learns block by block.</h1>
        <p className="v-lede">
          {ai ? `${count(ai.models.length)} small models live on the chain.` : "Small models live on the chain."} When a block is won, its simulation&apos;s model gets a lesson{net === "mainnet" || net === null ? " from real public records" : ""}, and every node does the same arithmetic. Every {count(ai?.window_blocks ?? 720)} blocks they sit an exam on records they have never seen.
        </p>
        {net !== null && net !== "mainnet" ? <p className="v-gap-s"><span className="v-state">{net} data</span></p> : null}
      </AiStage>
      {ai ? (
        <section className="v-sec is-tight">
          <Strip label="The models at a glance">
            <Stat value={count(ai.models.reduce((n, m) => n + m.version, 0))} label="lessons given" />
            {open ? <Stat value={`${count(open.done)} / ${open.of}`} label={`blocks into exam ${open.closed - first + 1}`} /> : null}
            {open ? <Stat value={count(open.left)} label={graded ? "blocks until the next grade" : "blocks until the first grade"} /> : null}
            <Stat value={count(marked)} label="answers marked in this exam" />
            <Stat value={`${graded} / ${ai.models.length}`} label="models with a final grade" />
          </Strip>
        </section>
      ) : null}
      {ai && ai.models.length ? (
        <section className="v-sec is-tight" aria-labelledby="models">
          <Head id="models" title="What each model is learning" lede="Each one is graded only against its own constant guess. They are listed by code: none is ranked above another." />
          <div className="v-list">
            {sorted.map((m) => {
              const sim = simOf(m.table_id, tables.find((t) => t.table_id === m.table_id) ?? { code: m.code, name: m.code });
              const skill = skillNumber(m.open_window);
              const paused = lite.find((x) => x.id === m.table_id)?.paused ?? false;
              return (
                <Link key={m.table_id} href={`/ai/${m.code}`}>
                  <div>
                    <h3 className="v-h3">{sim.name}</h3>
                    <p className="v-small v-faint">
                      {m.code}, {plural(m.version, "lesson")}
                    </p>
                  </div>
                  <div>
                    <span className="v-list__k">The question</span>
                    {sim.question || "Its question is in the registry of the chain."}
                  </div>
                  <div>
                    {skill === null ? (
                      <>
                        <span className="v-list__k">Skill</span>
                        {paused ? "Not graded: its simulation left the draw" : "Not graded yet"}
                      </>
                    ) : (
                      <>
                        <span className="v-list__k">Skill so far, {plural(m.open_window?.scored_runs ?? 0, "answer")}</span>
                        <span className="v-fig v-list__big">{`${skill >= 0 ? "+" : "\u2212"}${share(Math.abs(skill))}`}</span>
                        <Meter part={skill} />
                      </>
                    )}
                  </div>
                  <span className="v-state">{paused ? "paused" : m.training_only ? "training only" : "learning"}</span>
                </Link>
              );
            })}
          </div>
        </section>
      ) : null}
      <div className="v-sec is-tight v-in ai-main">
      <AiLiveProvider apiBase={base} ai={ai} history={history} tables={tables} netChainId={chainId}>
        {ai ? null : <AiHero />}
        {ai ? (
          ai.models.length === 0 ? (
            <EmptyState title="No model yet" headingLevel={2}>
              This chain has no AI model, so its blocks train nothing.
            </EmptyState>
          ) : (
            <>
              <div className="ai-split">
                <AiTimeline />
                <AiFeed />
              </div>
              <AiCompare />
              <AiHow size={ai.window_blocks} example={exampleOf(ai.models)} net={net} />
              <AiRealData net={net} trainingOnly={ai.models.filter((m) => m.training_only).map((m) => m.code)} />
              <AiReserves />
              <section className="ai-section" aria-labelledby="ai-raw-h">
                <div className="ai-section__head">
                  <h2 id="ai-raw-h" className="t-h2">
                    The raw figures
                  </h2>
                  <p className="ai-section__lede">Exactly what the public API says at block {figure(ai.height)}, for anyone who wants to check the pictures above.</p>
                </div>
                <DataTable caption="AI models by table" columns={COLUMNS} rows={sorted} getKey={(m) => String(m.table_id)} density="compact" />
              </section>
            </>
          )
        ) : null}
      </AiLiveProvider>
      </div>
    </>
  );
}
