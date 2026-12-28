// Campaigns (ADR 0169, option A): the table sponsorships that are running, read from the public API. A campaign's record is removed by the chain
// when it ends, so only running ones are listed. Public chain data only; nothing here is a price or a promise.
import type { Metadata } from "next";

import Link from "next/link";

import { Amount, EmptyState } from "@swanomaly/ui/components";

import { PageHead } from "@/components/PageHead";
import { DataTable, type Col } from "@/components/DataTable";
import { serverFetch } from "@/lib/api";
import { figure } from "@/lib/format";
import { LoadError } from "@/components/Phase";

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
  { id: "table", header: "Table", numeric: true, cell: (c) => <Link href={`/tables/${c.table_id}`}>{c.table_id}</Link> },
  { id: "weight", header: "Weight added", numeric: true, cell: (c) => figure(c.weight) },
  { id: "start", header: "From block", numeric: true, cell: (c) => figure(c.start_height) },
  { id: "end", header: "To block", numeric: true, cell: (c) => figure(c.end_height - 1) },
  { id: "pool", header: "Pool not yet released", numeric: true, cell: (c) => <Amount value={c.pool_remaining} /> },
  { id: "tx", header: "Transaction", wrap: true, cell: (c) => <code>{c.id}</code> },
];

async function running(): Promise<Campaign[] | null> {
  const base = process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://127.0.0.1:38550";
  try {
    const r = await serverFetch(`${base}/v1/sponsorships`);
    return r.ok ? ((await r.json()) as Campaign[]) : null;
  } catch {
    return null;
  }
}

export default async function Campaigns() {
  const campaigns = await running();
  return (
    <>
      <PageHead
        crumbs={[{ label: "Overview", href: "/" }, { label: "Blocks", href: "/blocks" }, { label: "Campaigns" }]}
        title="Campaigns"
        lede={`${campaigns ? `${campaigns.length === 0 ? "None" : figure(campaigns.length)} running now. ` : ""}A sponsorship adds draw weight to one simulation for a number of blocks, so more blocks are won on it.`}
      />
      <div className="v-sec is-tight v-in">
        <p className="v-lede">
          Half of what the sponsor sends is burned, the other half is released to the miners of the blocks won on that table; what is left at the end goes to the share pool of the last block. Only running campaigns are listed: the chain removes the record when a campaign ends.
        </p>
      {campaigns === null ? (
        <LoadError title="The campaigns did not load" headingLevel={2}>
          The explorer could not reach the public API. Reload the page to try again.
        </LoadError>
      ) : campaigns.length === 0 ? (
        <EmptyState title="No campaign is running" icon="layers" headingLevel={2}>
          A campaign appears here from the block after its sponsorship transaction.
        </EmptyState>
      ) : (
        <DataTable caption="Running campaigns" columns={COLUMNS} rows={campaigns} getKey={(c) => c.id} density="compact" />
      )}
      </div>
    </>
  );
}
