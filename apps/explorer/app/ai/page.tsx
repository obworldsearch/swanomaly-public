// AI (ADR 0142): every block trains the model of its table and every node recomputes it. Every 720 blocks each model is scored on
// simulation runs it never trained on, against a constant baseline guess. A measurement only: it changes nothing that is accepted or paid.
import type { Metadata } from "next";
import Link from "next/link";

import { EmptyState, ErrorState, StatTile } from "@swanomaly/ui/components";
import type { AiModel } from "@swanomaly/sdk";

import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { api } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { brierText, hasScore, skillText } from "@/lib/ai";
import { figure } from "@/lib/format";

export const metadata: Metadata = { title: "AI" };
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
  { id: "base", header: "Baseline error", numeric: true, cell: (m) => brierText(m.last_frozen?.baseline_brier) },
  { id: "open", header: "Current window", numeric: true, cell: (m) => skillText(m.open_window) },
  { id: "runs", header: "Runs scored (current)", numeric: true, cell: (m) => figure(m.open_window?.scored_runs ?? 0) },
];

export default async function AiPage() {
  const ai = await api().ai().catch(() => null);
  const scored = ai ? ai.models.filter(hasScore).length : 0;
  // The window that holds block `first_scored_height` closes on the last block of its 720.
  const firstClose = ai ? (Math.floor(ai.first_scored_height / ai.window_blocks) + 1) * ai.window_blocks - 1 : 0;
  return (
    <div className="ex-main ex-stack">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "AI" }]} />
        <header className="ex-pagehead">
          <div>
            <h1 className="t-headline">AI</h1>
            <p className="t-lead">
              Every block trains the AI model of the table it was won on, and every node recomputes that training. The models are scored on runs
              they never trained on, in windows of {ai ? figure(ai.window_blocks) : "720"} blocks.
            </p>
          </div>
        </header>
      </div>
      {ai === null ? (
        <ErrorState title="The AI figures did not load" headingLevel={2}>
          The explorer could not reach the public API. Nothing is shown rather than a guess. Reload the page to try again.
        </ErrorState>
      ) : (
        <>
          <section className="ex-figures ex-figures--page" aria-label="AI at a glance">
            <StatTile size="lg" label="Tables with a model" value={figure(ai.models.length)} />
            <StatTile size="lg" label="Training steps in total" value={figure(ai.models.reduce((n, m) => n + m.version, 0))} />
            <StatTile size="lg" label="Models scored so far" value={figure(scored)} />
            <StatTile size="lg" label="Chain height" value={figure(ai.height)} />
          </section>
          <section aria-labelledby="how-h" className="ex-stack-sm">
            <h2 id="how-h" className="t-h2">
              How to read the score
            </h2>
            <p className="t-body">
              The model error is the mean squared error of the model&apos;s predictions on the held-out runs; the baseline error is the same
              measure for a constant guess. A lower model error than baseline error (a positive percentage) means the model learned something
              the constant guess does not know. The score is a measurement: it never changes which blocks are accepted or what is paid, and
              it confirms nothing.
            </p>
            {scored === 0 ? (
              <p className="t-body">
                No window is scored yet: scoring starts at block {figure(ai.first_scored_height)}, and the first scored window closes at block{" "}
                {figure(firstClose)}.
              </p>
            ) : null}
          </section>
          {ai.models.length === 0 ? (
            <EmptyState title="No model yet">This chain has no AI model.</EmptyState>
          ) : (
            <DataTable caption="AI models by table" hideCaption={false} columns={COLUMNS} rows={ai.models} getKey={(m) => String(m.table_id)} density="compact" />
          )}
        </>
      )}
    </div>
  );
}
