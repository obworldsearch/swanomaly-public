// Miners: who won the latest blocks, from public chain data. Shares are paid to many more addresses than win blocks; the
// winners are what the block headers state, so that is what is counted here. The Network page counts every address.
import type { Metadata } from "next";
import Link from "next/link";

import { Badge, EmptyState, Hash, StatTile } from "@swanomaly/ui/components";

import { Draw } from "@/components/Draw";
import { PageHead } from "@/components/PageHead";
import { DataTable, type Col } from "@/components/DataTable";
import { Tick } from "@/components/Tick";
import { api } from "@/lib/api";
import { figure } from "@/lib/format";
import { percent, tally, type MinerRow } from "@/lib/miners";
import { loadNetworkHistory } from "@/lib/net-load";
import { networkOfAddress } from "@/lib/net-name";

import "../net.css";
import { LoadError } from "@/components/Phase";

export const metadata: Metadata = { title: "Miners" };
export const dynamic = "force-dynamic";

const PAGE = 100;
const PAGES = 5;
const TOP = 10;

/** Up to PAGES x PAGE of the latest blocks, newest first (null when the API cannot be reached). */
async function latest(): Promise<{ height: number; miner: string }[] | null> {
  const client = api();
  const all: { height: number; miner: string }[] = [];
  let before: number | undefined;
  for (let i = 0; i < PAGES; i++) {
    const page = await client.blocks({ before, limit: PAGE }).catch(() => null);
    if (page === null) return all.length > 0 ? all : null;
    if (page.length === 0) break;
    all.push(...page.filter((b) => b.height > 0).map((b) => ({ height: b.height, miner: b.miner })));
    const oldest = page[page.length - 1]?.height ?? 0;
    if (oldest <= 0) break;
    before = oldest;
  }
  return all;
}

export default async function MinersPage() {
  const [blocks, history] = await Promise.all([latest(), loadNetworkHistory(24)]);
  const net = networkOfAddress(blocks?.[0]?.miner);
  const head = (
    <PageHead
      crumbs={[{ label: "Overview", href: "/" }, { label: "Mining", href: "/mining" }, { label: "Miners" }]}
      title={<>Miners {net && net.id !== "mainnet" ? <Badge tone="neutral">{net.label}</Badge> : null}</>}
      lede={`Who won the latest blocks. A winner is the address a block header names. Shares are paid to many more addresses than win blocks: open a block to see them.${net?.id === "testnet" ? " These are testnet blocks." : ""}`}
    />
  );
  if (blocks === null) {
    return (
      <>
        {head}
        <div className="v-sec is-tight v-in">
        <LoadError title="The miners did not load" headingLevel={2}>
          The explorer could not reach the public API. Reload the page to try again.
        </LoadError>
        </div>
      </>
    );
  }
  const rows = tally(blocks);
  if (rows.length === 0) {
    return (
      <>
        {head}
        <div className="v-sec is-tight v-in">
        <EmptyState title="No block yet" icon="cube" headingLevel={2}>
          Winners appear here as soon as the chain moves.
        </EmptyState>
        </div>
      </>
    );
  }
  const columns: Col<MinerRow>[] = [
    { id: "rank", header: "#", numeric: true, cell: (r) => rows.indexOf(r) + 1 },
    { id: "address", header: "Address", cell: (r) => <Hash value={r.address} kind="address" href={`/address/${r.address}`} head={14} tail={8} /> },
    { id: "blocks", header: "Blocks won", numeric: true, cell: (r) => figure(r.blocks) },
    { id: "share", header: "Share of blocks", numeric: true, cell: (r) => percent(r.permille) },
    { id: "latest", header: "Latest block", numeric: true, cell: (r) => figure(r.latest) },
  ];
  const top = rows.slice(0, TOP);
  const best = rows[0]!;
  return (
    <>
      {head}
      <div className="v-sec is-tight v-in">
      <section className="net-hero" data-variant="band" aria-labelledby="win-h">
        <div className="net-hero__grid">
          <div className="net-hero__copy">
            <h2 id="win-h" className="t-h3">
              Different block winners
            </h2>
            <p className="net-count">
              <Tick value={rows.length} />
            </p>
            <p className="net-count__label">
              {rows.length === 1 ? "address" : "different addresses"} won at least one of the latest {figure(blocks.length)} {blocks.length === 1 ? "block" : "blocks"}. The most successful one won {percent(best.permille)} of them.
            </p>
            {history ? (
              <p className="net-count__label">
                On the whole chain, {figure(history.roles.miners)} {history.roles.miners === 1 ? "address has" : "different addresses have"} won a block and {figure(history.total)} addresses have been seen in any role. <Link href="/network" className="ex-link">See the network</Link>
              </p>
            ) : null}
          </div>
          <div className="net-hero__stage">
            <h3 className="t-h3">The {top.length === 1 ? "winner" : `${top.length} most successful winners`}</h3>
            <ol className="net-bars" role="list">
              {top.map((r, i) => (
                <li key={r.address} className="net-bar">
                  <span className="net-bar__who">
                    <span className="net-bar__rank" aria-hidden="true">
                      {i + 1}
                    </span>
                    <Hash value={r.address} kind="address" href={`/address/${r.address}`} head={10} tail={6} />
                  </span>
                  <Draw
                    box="0 0 100 6"
                    shapes={[
                      ["rect", { className: "net-bar__track", x: 0, y: 0, width: 100, height: 6, rx: 3 }],
                      ["rect", { className: "net-bar__fill", x: 0, y: 0, width: Math.max(3, (r.blocks / best.blocks) * 100), height: 6, rx: 3 }],
                    ]}
                  />
                  <span className="net-bar__n">
                    {figure(r.blocks)}
                    <span>{percent(r.permille)}</span>
                  </span>
                </li>
              ))}
            </ol>
          </div>
        </div>
        <p className="net-honest">An address is a winner when a block header names it. The same person may use several addresses, so this is a count of addresses, not of people.</p>
      </section>
      <section className="ex-figures ex-figures--page" aria-label="Miner figures">
        <StatTile size="lg" label="Different winners" value={figure(rows.length)} />
        <StatTile size="lg" label="Blocks counted" value={figure(blocks.length)} />
        <StatTile size="lg" label="Latest block" value={figure(blocks[0]?.height ?? 0)} />
        <StatTile size="lg" label="Top winner's share" value={percent(best.permille)} />
      </section>
      <DataTable caption="Block winners, most blocks first" columns={columns} rows={rows} getKey={(r) => r.address} density="compact" />
      <p className="card-note">Counted over the latest {figure(blocks.length)} blocks.</p>
      </div>
    </>
  );
}
