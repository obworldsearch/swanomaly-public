// Miners: who won the latest blocks, from public chain data. Shares are paid to many more addresses than win blocks;
// the winners are what the block headers state, so that is what is counted here.
import type { Metadata } from "next";

import { EmptyState, ErrorState, Hash, StatTile } from "@swanomaly/ui/components";

import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { api } from "@/lib/api";
import { figure } from "@/lib/format";
import { percent, tally, type MinerRow } from "@/lib/miners";

export const metadata: Metadata = { title: "Miners" };
export const dynamic = "force-dynamic";

const PAGE = 100;
const PAGES = 5;

/** Up to PAGES x PAGE of the latest blocks, newest first (null when the API cannot be reached). */
async function latest(): Promise<{ height: number; miner: string }[] | null> {
  const client = api();
  const all: { height: number; miner: string }[] = [];
  let before: number | undefined;
  for (let i = 0; i < PAGES; i++) {
    const page = await client.blocks({ before, limit: PAGE }).catch(() => null);
    if (page === null) return all.length > 0 ? all : null;
    if (page.length === 0) break;
    all.push(...page.map((b) => ({ height: b.height, miner: b.miner })));
    const oldest = page[page.length - 1]?.height ?? 0;
    if (oldest <= 0) break;
    before = oldest;
  }
  return all;
}

export default async function MinersPage() {
  const blocks = await latest();
  const head = (
    <div>
      <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Miners" }]} />
      <header className="ex-pagehead">
        <div>
          <h1 className="t-headline">Miners</h1>
          <p className="t-lead">Who won the latest blocks. Shares are paid to many more addresses than win blocks: open a block to see them.</p>
        </div>
      </header>
    </div>
  );
  if (blocks === null) {
    return (
      <div className="ex-main ex-stack">
        {head}
        <ErrorState title="The miners did not load" headingLevel={2}>
          The explorer could not reach the public API. Reload the page to try again.
        </ErrorState>
      </div>
    );
  }
  const rows = tally(blocks);
  if (rows.length === 0) {
    return (
      <div className="ex-main ex-stack">
        {head}
        <EmptyState title="No block yet" icon="cube" headingLevel={2}>
          Winners appear here as soon as the chain moves.
        </EmptyState>
      </div>
    );
  }
  const columns: Col<MinerRow>[] = [
    { id: "rank", header: "#", numeric: true, cell: (r) => rows.indexOf(r) + 1 },
    { id: "address", header: "Address", cell: (r) => <Hash value={r.address} kind="address" href={`/address/${r.address}`} head={14} tail={8} /> },
    { id: "blocks", header: "Blocks won", numeric: true, cell: (r) => figure(r.blocks) },
    { id: "share", header: "Share of blocks", numeric: true, cell: (r) => percent(r.permille) },
    { id: "latest", header: "Latest block", numeric: true, cell: (r) => figure(r.latest) },
  ];
  return (
    <div className="ex-main ex-stack">
      {head}
      <section className="ex-figures ex-figures--page" aria-label="Miner figures">
        <StatTile size="lg" label="Different winners" value={figure(rows.length)} />
        <StatTile size="lg" label="Blocks counted" value={figure(blocks.length)} />
        <StatTile size="lg" label="Latest block" value={figure(blocks[0]?.height ?? 0)} />
      </section>
      <DataTable caption="Block winners, most blocks first" columns={columns} rows={rows} getKey={(r) => r.address} density="compact" />
      <p className="card-note">
        Counted over the latest {figure(blocks.length)} blocks. An address is a winner when a block header names it; the same person may use several addresses.
      </p>
    </div>
  );
}
