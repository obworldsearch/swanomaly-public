// Block (§17.2), three reading levels: the header and four figures at a glance; the proof panel (the winning attempt and its
// checks, assembled step by step, re-computed in the browser); and the raw fields, transactions, paid shares and rewards.
// Everything is public and replayable.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { Suspense } from "react";

import { ApiError } from "@swanomaly/sdk";
import { Badge, EmptyState, Icon, StatTile } from "@swanomaly/ui/components";
import { Seal } from "@swanomaly/ui/react";

import { AddressLine } from "@/components/AddressLine";
import { BlockRecord } from "@/components/BlockRecord";
import { BlockTxs } from "@/components/BlockTxs";
import { ContributionPanel } from "@/components/ContributionPanel";
import { Crumbs } from "@/components/Crumbs";
import { LiveConfirmations } from "@/components/LiveConfirmations";
import { ProofPanel } from "@/components/ProofPanel";
import { api, publicApiBase } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { figure, short, utc } from "@/lib/format";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  const { id } = await params;
  return { title: /^\d+$/.test(id) ? `Block ${id}` : `Block ${short(id)}` };
}

export default async function BlockPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const client = api();
  // The registry and the reward data are read at the same time as the block when the id is a height.
  const detailRead = client.block(id);
  const tablesRead = client.tables().catch(() => null);
  const proofRead = (/^\d+$/.test(id) ? client.proofs(Number(id), 1) : detailRead.then((d) => client.proofs(d.block.height, 1))).catch(() => null);
  let detail;
  try {
    detail = await detailRead;
  } catch (e) {
    if (e instanceof ApiError && (e.status === 404 || e.status === 400)) notFound();
    throw e;
  }
  const b = detail.block;
  const [tables, proofs] = await Promise.all([tablesRead, proofRead]);
  const proof = proofs?.find((p) => p.height === b.height && p.hash === b.hash);
  const table = tables?.find((t) => t.table_id === b.table_id);
  const hasNext = b.confirmations > 1;
  return (
    <div className="ex-main ex-stack">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Blocks", href: "/blocks" }, { label: `Block ${figure(b.height)}` }]} />
        <header className="ex-blockhead">
          <div className="ex-blockhead__seal">
            <Seal hash={b.hash} height={b.height} tableId={b.table_id} size={112} />
          </div>
          <div className="ex-blockhead__text">
            <p className="t-eyebrow">Block</p>
            <h1 className="ex-bignum">{figure(b.height)}</h1>
            <p className="ex-blockhead__meta">
              <time dateTime={new Date(b.timestamp * 1000).toISOString()}>{utc(b.timestamp)}</time>
              <span aria-hidden="true">·</span>
              <LiveConfirmations height={b.height} initial={b.confirmations} />
            </p>
            <div className="ex-blockhead__hash">
              <AddressLine value={b.hash} kind="block hash" />
            </div>
          </div>
          <nav className="ex-pager" aria-label="Neighbouring blocks">
            {b.height > 0 ? (
              <Link href={`/block/${b.height - 1}`} className="swn-btn" data-variant="secondary" data-size="md" rel="prev">
                <Icon name="arrow-left" size={16} />
                <span className="swn-btn__label">Previous</span>
              </Link>
            ) : null}
            {hasNext ? (
              <Link href={`/block/${b.height + 1}`} className="swn-btn" data-variant="secondary" data-size="md" rel="next">
                <span className="swn-btn__label">Next</span>
                <Icon name="arrow-right" size={16} />
              </Link>
            ) : (
              <Badge tone="live" dot>
                Latest block
              </Badge>
            )}
          </nav>
        </header>
      </div>

      <section className="ex-figures ex-figures--page" aria-label="Block at a glance">
        <StatTile size="lg" label="Table" value={table ? <span className={`ex-tilechip ${famClass(b.table_id)}`}><span className="ex-tilechip__code">{table.code}</span></span> : <span>{b.table_id}</span>} unit={table ? table.name : `version ${b.table_version}`} />
        <StatTile size="lg" label="Rarity" value={b.rarity_bits} unit="bits" />
        <StatTile size="lg" label="Difficulty" value={b.difficulty_bits} unit="bits" />
        <StatTile size="lg" label="Paid shares" value={figure(detail.shares.length)} unit={`${figure(b.tx_count)} ${b.tx_count === 1 ? "transaction" : "transactions"}`} />
      </section>

      <ProofPanel
        apiBase={publicApiBase()}
        height={b.height}
        hash={b.hash}
        prevHash={b.prev_hash}
        nonce={b.height > 0 ? b.nonce : null}
        traceDigest={b.height > 0 ? b.trace_digest : null}
        table={{ id: b.table_id, code: table?.code ?? null, name: table?.name ?? null, version: b.table_version, fam: famClass(b.table_id) }}
        shares={detail.shares.map((s) => ({ position: s.position, miner: s.miner }))}
      />

      <div className="ex-grid-2">
        <BlockRecord block={b} sharesPaid={detail.shares.length} listingReward={detail.listing_reward} tables={tables ? tables.map(({ table_id, code, name, family, status }) => ({ table_id, code, name, family, status })) : null} proof={proof ?? null} />
      </div>

      <section aria-labelledby="txs" className="card">
        <div className="card-head">
          <h2 id="txs" className="t-h2">
            Transactions ({figure(detail.transactions.length)})
          </h2>
        </div>
        {detail.transactions.length === 0 ? (
          <EmptyState title="No transaction in this block" icon="inbox" headingLevel={3}>
            Blocks without transactions still carry a proof of work and pay their rewards.
          </EmptyState>
        ) : (
          <BlockTxs rows={detail.transactions.map((t) => ({ id: t.id, kind: t.kind, sender: t.sender, amount: t.amount, fee: t.fee }))} />
        )}
      </section>

      <Suspense fallback={<div className="card"><span className="sk sk-line w-m sk-gap" /><span className="sk sk-chart" /></div>}>
        <ContributionPanel />
      </Suspense>
    </div>
  );
}
