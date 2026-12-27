// Tables (§17.2): the Table Registry, public fields only (§7.2). Each table carries its family colour and its label, the share of the
// draw it has, and the AI model it trains.
import type { Metadata } from "next";

import { EmptyState } from "@swanomaly/ui/components";
import { fetchAiHistory } from "@swanomaly/sdk/ai-history";
import type { Table } from "@swanomaly/sdk";
import { FAMILY_NAMES } from "@swanomaly/ui";

import { AiLiveProvider } from "@/components/ai-live";
import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { TablesBoard } from "@/components/tables-board";
import { api, publicApiBase, serverFetch } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { networkKind } from "@/lib/ai";
import { figure } from "@/lib/format";

import "@/components/ai.css";
import { LoadError } from "@/components/Phase";

export const metadata: Metadata = { title: "Tables", description: "The science tables miners explore, each with its own small AI model." };
export const dynamic = "force-dynamic";

const COLUMNS: Col<Table>[] = [
  { id: "code", header: "Table", cell: (t) => <span className={`fchip ${famClass(t.table_id)}`}><code>{t.code}</code></span> },
  { id: "id", header: "Id", numeric: true, cell: (t) => String(t.table_id) },
  { id: "name", header: "Name", wrap: true, cell: (t) => t.name },
  { id: "family", header: "Family", cell: (t) => FAMILY_NAMES[t.family] ?? t.family },
  { id: "version", header: "Version", numeric: true, cell: (t) => t.version },
  { id: "status", header: "Status", cell: (t) => t.status },
  { id: "weight", header: "Weight", numeric: true, cell: (t) => figure(t.weight + t.sponsored_weight) },
  { id: "cost", header: "Cost class", cell: (t) => t.cost_class },
];

export default async function Tables() {
  const client = api();
  const base = publicApiBase();
  const [tables, ai, chainId, history] = await Promise.all([
    client.tables().catch(() => null),
    client.ai().catch(() => null),
    client
      .network()
      .then((n) => n.node?.chain_id ?? null)
      .catch(() => null),
    fetchAiHistory(process.env.SWANOMALY_API ?? base, serverFetch),
  ]);
  const net = networkKind(chainId === null ? null : { node: { chain_id: chainId } });
  const active = tables?.filter((t) => t.status === "active") ?? [];
  const equal = active.length > 1 && active.every((t) => t.weight + t.sponsored_weight === active[0]!.weight + active[0]!.sponsored_weight);
  return (
    <div className="ex-main ai-main">
      <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Tables" }]} />
      <header className="ai-pagehead">
        <p className="t-eyebrow">
          Science tables
          {net !== null && net !== "mainnet" ? <span className="ai-nettag"> {net} data</span> : null}
        </p>
        <h1 className="t-headline">Tables{tables ? ` (${figure(tables.length)})` : ""}</h1>
        <p className="t-lead">
          Each block is won on one table: a scientific simulation that miners run. A table is drawn for every block in proportion to its weight
          {equal ? `, and here they all weigh the same, so each is drawn one block in ${figure(active.length)}` : ""}. Every table also trains a small AI model of its own. A table of weight 0 is training only: it is never drawn and no miner works on it.
          {net !== null && net !== "mainnet" ? ` This is the ${net}'s registry: it lists its own tables, not the mainnet launch set.` : ""}
        </p>
      </header>
      {tables === null ? (
        <LoadError title="The registry did not load" headingLevel={2}>
          The explorer could not reach the public API. Reload the page to try again.
        </LoadError>
      ) : tables.length === 0 ? (
        <EmptyState title="The registry is empty" icon="layers" headingLevel={2}>
          Tables appear here once the chain lists them.
        </EmptyState>
      ) : (
        <AiLiveProvider apiBase={base} ai={ai} history={history} tables={tables} netChainId={chainId}>
          <TablesBoard registry={tables} />
          <section className="ai-section" aria-labelledby="reg-h">
            <div className="ai-section__head">
              <h2 id="reg-h" className="t-h2">
                The registry
              </h2>
              <p className="ai-section__lede">The public fields of every table, as the chain lists them.</p>
            </div>
            <DataTable caption="Table registry" columns={COLUMNS} rows={tables} getKey={(t) => `${t.table_id}-${t.version}`} density="compact" />
          </section>
        </AiLiveProvider>
      )}
    </div>
  );
}
