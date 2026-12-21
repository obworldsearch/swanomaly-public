// Campaigns (ADR 0169, option A): the table sponsorships that are running, read from the public API. A campaign's record is removed by the chain
// when it ends, so only running ones are listed. Public chain data only; nothing here is a price or a promise.
import type { Metadata } from "next";

import { ErrorState, EmptyState } from "@swanomaly/ui/components";

import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { figure } from "@/lib/format";

export const metadata: Metadata = { title: "Campaigns", description: "Table sponsorships that are running." };
export const dynamic = "force-dynamic";

type Campaign = {
  id: string;
  table_id: number;
  weight: number;
  start_height: number;
  end_height: number;
  pool_remaining: number;
};

const COLUMNS: Col<Campaign>[] = [
  { id: "table", header: "Table", numeric: true, cell: (c) => String(c.table_id) },
  { id: "weight", header: "Weight added", numeric: true, cell: (c) => figure(c.weight) },
  { id: "start", header: "From block", numeric: true, cell: (c) => figure(c.start_height) },
  { id: "end", header: "To block", numeric: true, cell: (c) => figure(c.end_height - 1) },
  { id: "pool", header: "Pool not yet released (cygnets)", numeric: true, cell: (c) => figure(c.pool_remaining) },
  { id: "tx", header: "Transaction", wrap: true, cell: (c) => <code>{c.id}</code> },
];

async function running(): Promise<Campaign[] | null> {
  const base = process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
  try {
    const r = await fetch(`${base}/v1/sponsorships`, { cache: "no-store", signal: AbortSignal.timeout(8000) });
    return r.ok ? ((await r.json()) as Campaign[]) : null;
  } catch {
    return null;
  }
}

export default async function Campaigns() {
  const campaigns = await running();
  return (
    <div className="ex-main">
      <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Campaigns" }]} />
      <header>
        <h1 className="t-headline">Campaigns{campaigns ? ` (${figure(campaigns.length)})` : ""}</h1>
        <p className="t-lead">
          A sponsorship adds draw weight to one table for a number of blocks, so more blocks are won on it. Half of what the sponsor sends is burned, the other half is
          released to the miners of the blocks won on that table. Only running campaigns are listed: the chain removes the record when a campaign ends.
        </p>
      </header>
      {campaigns === null ? (
        <ErrorState title="The campaigns did not load" headingLevel={2}>
          The explorer could not reach the public API. Reload the page to try again.
        </ErrorState>
      ) : campaigns.length === 0 ? (
        <EmptyState title="No campaign is running" icon="layers" headingLevel={2}>
          A campaign appears here from the block after its sponsorship transaction.
        </EmptyState>
      ) : (
        <DataTable caption="Running campaigns" columns={COLUMNS} rows={campaigns} getKey={(c) => c.id} density="compact" />
      )}
    </div>
  );
}
