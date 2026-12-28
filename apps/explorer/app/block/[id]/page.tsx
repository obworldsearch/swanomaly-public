// Block (§17.2), three reading levels: the header and four figures at a glance; the proof panel (the winning attempt and its
// checks, assembled step by step, re-computed in the browser); and the raw fields, transactions, paid shares and rewards.
// Everything is public and replayable.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { Suspense } from "react";

import { ApiError } from "@swanomaly/sdk";
import { Badge, EmptyState } from "@swanomaly/ui/components";
import { Seal } from "@swanomaly/ui/react";

import { AddressLine } from "@/components/AddressLine";
import { BlockRecord } from "@/components/BlockRecord";
import { BlockTxs } from "@/components/BlockTxs";
import { ContributionPanel } from "@/components/ContributionPanel";
import { LiveConfirmations } from "@/components/LiveConfirmations";
import { RelTime } from "@/components/RelTime";
import { ProofPanel } from "@/components/ProofPanel";
import { api, publicApiBase } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { networkOfAddress } from "@/lib/net-name";
import { figure, short, utc } from "@/lib/format";
import { BlockScene } from "@/components/BlockScene";
import { PagedRows } from "@/components/Paged";
import { SimChip } from "@/components/Sigil";
import { Meter, More, Stat, Strip } from "@/components/ui";
import { count, endAddress, fixed, midAddress, simIn } from "@/lib/view";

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
  const around = await client.blocks({ before: b.height + 4, limit: 8 }).catch(() => []);
  const registry = (tables ?? []).map(({ table_id, code, name }) => ({ table_id, code, name }));
  const sim = simIn(registry, b.table_id);
  const below = around.find((x) => x.height === b.height - 1);
  const paid = [...detail.shares.reduce((m, s) => m.set(s.miner, (m.get(s.miner) ?? 0) + 1), new Map<string, number>())].sort((x, y) => y[1] - x[1]);
  const proof = proofs?.find((p) => p.height === b.height && p.hash === b.hash);
  const table = tables?.find((t) => t.table_id === b.table_id);
  const net = networkOfAddress(b.miner);
  const hasNext = b.confirmations > 1;
  return (
    <>
      <BlockScene
        height={b.height}
        sim={sim.kind}
        group={sim.group}
        mine={detail.shares.slice(0, 200).map((s) => s.miner === b.miner)}
        near={around.filter((x) => x.height !== b.height && Math.abs(x.height - b.height) <= 3).map((x) => ({ h: x.height, g: simIn(registry, x.table_id).group, id: x.table_id, name: simIn(registry, x.table_id).name, shares: x.share_count, when: utc(x.timestamp) }))}
        hint={b.height === 0 ? "The start of the chain." : sim.kind === null ? "The block and its neighbours." : `Animated illustration of the ${sim.name.toLowerCase()} simulation. The winning run itself is replayed by every node.`}
      >
        <p className="v-over">
          <SimChip sim={sim} full {...(b.height > 0 ? { href: `/tables/${table?.code ?? b.table_id}` } : {})} />
        </p>
        <h1 className="v-h1">Block {figure(b.height)}</h1>
        <p className="v-lede">
          {b.height > 0 ? (
            <>
              Won{" "}
              <RelTime timestamp={b.timestamp} long /> by{" "}
              <Link className="v-link is-plain v-mono" href={`/address/${b.miner}`}>
                {endAddress(b.miner)}
              </Link>
              , on a run of this simulation. {sim.about}
            </>
          ) : (
            "The first block. It was written by hand, not mined."
          )}
        </p>
        <nav className="v-btns" aria-label="Neighbouring blocks">
          {b.height > 0 ? (
            <Link href={`/block/${b.height - 1}`} className="v-btn" rel="prev">
              Block {figure(b.height - 1)}
            </Link>
          ) : null}
          {hasNext ? (
            <Link href={`/block/${b.height + 1}`} className="v-btn" rel="next">
              Block {figure(b.height + 1)}
            </Link>
          ) : (
            <Badge tone="live" dot>
              Latest block
            </Badge>
          )}
        </nav>
      </BlockScene>
      <section className="v-sec is-tight">
        <Strip label="Block at a glance">
          <Stat value={figure(detail.shares.length)} label="shares paid" />
          <Stat value={b.difficulty_bits} label="bits of difficulty" />
          <Stat value={b.rarity_bits} label="bits of rarity" />
          {below && b.height > 1 ? <Stat value={count(Math.max(0, b.timestamp - below.timestamp))} unit="s" label="after the block below" /> : null}
          <Stat value={figure(b.tx_count)} label={b.tx_count === 1 ? "transaction" : "transactions"} />
        </Strip>
      </section>
      <section className="v-sec is-tight">
        <div className="v-cols">
          <div className="v-c3">
            <div className="ex-blockhead__seal">
              <Seal hash={b.hash} height={b.height} tableId={b.table_id} size={200} />
            </div>
            <p className="v-small v-faint">The seal of this block, drawn from its hash.</p>
          </div>
          <div className="v-c8">
            <h2 className="v-h3">Record</h2>
            <dl className="v-kv">
              <dt>Time</dt>
              <dd>
                <time dateTime={new Date(b.timestamp * 1000).toISOString()}>{utc(b.timestamp)}</time>
              </dd>
              <dt>Confirmations</dt>
              <dd>
                <LiveConfirmations height={b.height} initial={b.confirmations} />
              </dd>
              <dt>Block hash</dt>
              <dd>
                <AddressLine value={b.hash} kind="block hash" />
              </dd>
              {b.height > 0 ? (
                <>
                  <dt>Parent hash</dt>
                  <dd>
                    <Link className="v-mono v-any" href={`/block/${b.height - 1}`}>
                      {b.prev_hash}
                    </Link>
                  </dd>
                </>
              ) : null}
              <dt>Table version</dt>
              <dd>{b.table_version}</dd>
              {b.height >= 300 && net?.id === "mainnet" ? (
                <>
                  <dt>Rarity rule</dt>
                  <dd>Open lottery since block 300: rarity gives no advantage in the draw of the winner</dd>
                </>
              ) : null}
            </dl>
          </div>
        </div>
      </section>
      <div className="v-sec is-tight v-in">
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

      <section aria-labelledby="shares">
        <h2 id="shares" className="t-h2">
          Who was paid for shares
        </h2>
        <div className="v-gap-s">
          <PagedRows
            caption="Paid shares of this block, by address"
            heads={[{ head: "Address" }, { head: "Shares", num: true }, { head: "Part of the block" }]}
            per={12}
            empty="No share was listed."
            rows={paid.map(([address, k]) => ({ key: address, cells: [<Link key="a" className="is-row v-mono" href={`/address/${address}`}>{midAddress(address)}</Link>, figure(k), <span key="m"><Meter part={k / detail.shares.length} /><span className="sr-only">{fixed((100 * k) / detail.shares.length, 1)} %</span></span>] }))}
          />
        </div>
      </section>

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
      <p>
        <More href="/blocks">Every block</More>
      </p>
      </div>
    </>
  );
}
