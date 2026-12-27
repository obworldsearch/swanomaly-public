// The AIs trained by the miners (ADR 0142): every block trains the model of its table and every node recomputes it. Every 720 blocks each
// model is graded on runs it never trained on, against a constant guess. A measurement only: it changes nothing that is accepted or paid.
import type { Metadata } from "next";
import Link from "next/link";

import { EmptyState } from "@swanomaly/ui/components";
import { fetchAiHistory } from "@swanomaly/sdk/ai-history";
import type { AiModel } from "@swanomaly/sdk";

import { AiCards } from "@/components/ai-cards";
import { AiHero } from "@/components/ai-hero";
import { AiHow, AiRealData, AiReserves, exampleOf } from "@/components/ai-explain";
import { AiLiveProvider } from "@/components/ai-live";
import { AiCompare, AiFeed, AiTimeline } from "@/components/ai-sections";
import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { famClass } from "@/lib/activity";
import { api, publicApiBase, serverFetch } from "@/lib/api";
import { brierText, networkKind, skillText } from "@/lib/ai";
import { figure } from "@/lib/format";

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
  const [ai, tables, chainId, history] = await Promise.all([
    client.ai().catch(() => null),
    client.tables().catch(() => []),
    client
      .network()
      .then((n) => n.node?.chain_id ?? null)
      .catch(() => null),
    fetchAiHistory(process.env.SWANOMALY_API ?? base, serverFetch),
  ]);
  const net = networkKind(chainId === null ? null : { node: { chain_id: chainId } });
  const sorted = ai ? [...ai.models].sort((a, b) => a.code.localeCompare(b.code, "en", { numeric: true })) : [];
  return (
    <div className="ex-main ai-main">
      <Crumbs items={[{ label: "Overview", href: "/" }, { label: "AI" }]} />
      <AiLiveProvider apiBase={base} ai={ai} history={history} tables={tables} netChainId={chainId}>
        <AiHero />
        {ai ? (
          ai.models.length === 0 ? (
            <EmptyState title="No model yet" headingLevel={2}>
              This chain has no AI model, so its blocks train nothing.
            </EmptyState>
          ) : (
            <>
              <section className="ai-section" aria-labelledby="ai-models-h">
                <div className="ai-section__head">
                  <h2 id="ai-models-h" className="t-h2">
                    One model per table
                  </h2>
                  <p className="ai-section__lede">
                    Each card is a model of its own, graded only against its own constant guess. They are listed by table code, not by score: no table is ranked above another.
                  </p>
                </div>
                <AiCards />
              </section>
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
  );
}
