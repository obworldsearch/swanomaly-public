// Blocks (§17.2): a table, newest first, paged by height. The reading is server-side: no script is needed.
import type { Metadata } from "next";
import Link from "next/link";
import { Suspense } from "react";

import { EmptyState, Hash } from "@swanomaly/ui/components";

import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { RowsSkeleton } from "@/components/Skeletons";
import { RelTime } from "@/components/RelTime";
import { api } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { figure } from "@/lib/format";
import type { ChainBlock } from "@/lib/chain";
import { lite } from "@/lib/chain";
import { LoadError } from "@/components/Phase";

export const metadata: Metadata = { title: "Blocks" };
export const dynamic = "force-dynamic";

const PAGE = 50;

async function List({ before }: { before?: number | undefined }) {
  const client = api();
  const [blocks, tables] = await Promise.all([
    client.blocks({ before, limit: PAGE }).then((b) => b.map(lite)).catch(() => null),
    client.tables().catch(() => null),
  ]);
  if (blocks === null) {
    return (
      <LoadError title="The blocks did not load" headingLevel={2}>
        The explorer could not reach the public API. Reload the page to try again.
      </LoadError>
    );
  }
  if (blocks.length === 0) {
    return (
      <EmptyState title={before === undefined ? "No block yet" : "No older block"} icon="cube" headingLevel={2}>
        {before === undefined ? "New blocks appear here as soon as the chain moves." : "This is the start of the chain."}
      </EmptyState>
    );
  }
  const code = new Map((tables ?? []).map((t) => [t.table_id, t.code] as const));
  const oldest = blocks[blocks.length - 1]?.height ?? 0;
  const newest = blocks[0]?.height ?? 0;
  const columns: Col<ChainBlock>[] = [
    {
      id: "h",
      header: "Height",
      numeric: true,
      cell: (x) => (
        <Link href={`/block/${x.height}`} className="t-cell-id">
          {figure(x.height)}
        </Link>
      ),
    },
    { id: "hash", header: "Hash", cell: (x) => <Hash value={x.hash} kind="block" head={10} tail={6} /> },
    { id: "time", header: "Time", cell: (x) => <RelTime timestamp={x.timestamp} /> },
    {
      id: "table",
      header: "Table",
      cell: (x) => (
        <Link href={`/tables/${code.get(x.table_id) ?? x.table_id}`} className={`fchip ${famClass(x.table_id)}`}>
          <code>{code.get(x.table_id) ?? `#${x.table_id}`}</code>
        </Link>
      ),
    },
    { id: "rarity", header: "Rarity (bits)", numeric: true, cell: (x) => x.rarity_bits },
    { id: "miner", header: "Miner", cell: (x) => <Hash value={x.miner} kind="address" href={`/address/${x.miner}`} head={10} tail={6} /> },
    { id: "tx", header: "Tx", numeric: true, cell: (x) => x.tx_count },
    { id: "shares", header: "Shares", numeric: true, cell: (x) => x.share_count },
  ];
  return (
    <>
      <DataTable caption="Blocks, newest first" columns={columns} rows={blocks} getKey={(x) => x.hash} density="compact" />
      <div className="ex-tablefoot">
        <p>
          Showing blocks {figure(oldest)} to {figure(newest)}.
        </p>
        <div className="ex-actions-row">
          {before !== undefined ? (
            <Link href="/blocks" className="swn-btn" data-variant="secondary" data-size="md">
              <span className="swn-btn__label">Latest blocks</span>
            </Link>
          ) : null}
          {oldest > 0 ? (
            <Link href={`/blocks?before=${oldest}`} className="swn-btn" data-variant="secondary" data-size="md" rel="next">
              <span className="swn-btn__label">Older blocks</span>
            </Link>
          ) : null}
        </div>
      </div>
    </>
  );
}

export default async function Blocks({ searchParams }: { searchParams: Promise<{ before?: string }> }) {
  const { before } = await searchParams;
  const b = before && /^\d+$/.test(before) ? Number(before) : undefined;
  return (
    <div className="ex-main ex-stack">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Blocks" }]} />
        <header className="ex-pagehead">
          <div>
            <h1 className="t-headline">Blocks</h1>
            <p className="t-lead">Every block, newest first. Select a height to see its proof.</p>
          </div>
        </header>
      </div>
      <Suspense key={before ?? "latest"} fallback={<RowsSkeleton label="Loading the blocks" rows={12} cols={8} />}>
        <List before={b} />
      </Suspense>
    </div>
  );
}
