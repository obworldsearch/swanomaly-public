// Blocks (§17.2): the chain as one object, every block under it, then the pulse of the network. Blocks older than the ones this server
// keeps in memory are on a plain list paged by height (?before=), which needs no script.
import type { Metadata } from "next";
import Link from "next/link";
import { Suspense } from "react";

import { EmptyState, Hash } from "@swanomaly/ui/components";

import { PageHead } from "@/components/PageHead";
import { DataTable, type Col } from "@/components/DataTable";
import { RowsSkeleton } from "@/components/Skeletons";
import { RelTime } from "@/components/RelTime";
import { api } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { figure } from "@/lib/format";
import type { ChainBlock } from "@/lib/chain";
import { lite } from "@/lib/chain";
import { LoadError } from "@/components/Phase";
import { ChainView } from "@/components/ChainView";
import { Chart } from "@/components/Chart";
import { Head, Kv, More, Stat, Strip } from "@/components/ui";
import { chainPack } from "@/lib/chain-index";
import { gaps, perTable, pulse, size, tipOf } from "@/lib/pack";
import { attemptRate, formatRate } from "@/lib/stats";
import { count, fixed, inDraw, simIn } from "@/lib/view";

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

/** Mean over the blocks around each point: the trend, without the noise of one block. */
const smooth = (v: readonly number[], half: number): number[] =>
  v.map((_, i) => {
    const w = v.slice(Math.max(0, i - half), i + half + 1);
    return w.reduce((a, b) => a + b, 0) / w.length;
  });

async function Chain() {
  const client = api();
  const [pack, tables, network, campaigns] = await Promise.all([
    chainPack(),
    client.tables().catch(() => null),
    client.network().catch(() => null),
    client.sponsorships().catch(() => null),
  ]);
  if (!pack || size(pack) === 0) return null;
  const registry = (tables ?? []).map(({ table_id, code, name }) => ({ table_id, code, name }));
  const order = inDraw(tables).map((t) => t.table_id);
  const last = pulse(pack, 60);
  const n = network?.node ?? null;
  const every = Math.max(1, Math.ceil(size(pack) / 400));
  const trend = smooth(pack.d.slice(pack.from === 0 ? 1 : 0).map((d) => d / 100), 14)
    .map((y, i) => ({ x: pack.from + i + (pack.from === 0 ? 1 : 0), y }))
    .filter((_, i, all) => i % every === 0 || i === all.length - 1);
  const recent = Array.from({ length: Math.min(120, size(pack) - 1) }, (_, i) => size(pack) - Math.min(120, size(pack) - 1) + i);
  const per = [...perTable(pack)].sort((a, b) => b[1] - a[1]);
  const block = (h: number) => `Block ${count(h)}`;
  return (
    <ChainView pack={pack} registry={registry} order={order}>
      <section className="v-sec is-tight">
        <Strip label="The chain now">
          {last.seconds === null ? null : <Stat value={fixed(last.seconds, 1)} unit="s" label={`mean time, last ${last.blocks} blocks`} />}
          {network ? <Stat value={formatRate(attemptRate([...network.series].sort((a, b) => a.height - b.height)))} label="hashrate estimate" /> : null}
          <Stat value={fixed(pack.d[pack.d.length - 1]! / 100, 2)} label="difficulty, bits" />
          {network ? <Stat value={count(network.window_shares)} label={`shares, last ${count(network.window_blocks)} blocks`} /> : null}
          {n ? <Stat value={count(n.peers)} label="peers of this node" /> : null}
        </Strip>
      </section>
      <section className="v-sec is-tight" aria-labelledby="pulse">
        <Head id="pulse" title="Pulse of the network" lede="One hash here is one attempt: a full run of a simulation plus the final hash test. It cannot be compared with the hashrate of another chain." />
        <div className="v-charts">
          <div>
            <h3 className="v-h3">Time between blocks</h3>
            <Chart kind="bars" tone={1} points={gaps(pack).slice(-120).map((g) => ({ x: g.height, y: g.seconds }))} label="Seconds between each of the latest blocks and the one before" xName="Block" yName="Seconds" formatX={block} formatY={(y) => `${count(y)} s`} />
          </div>
          <div>
            <h3 className="v-h3">Difficulty{pack.from === 0 ? " since genesis" : ""}</h3>
            <Chart kind="line" tone={1} points={trend} label="Difficulty in bits, averaged over 29 blocks" xName="Block" yName="Bits, average over 29 blocks" formatX={block} formatY={(y) => `${y.toFixed(2)} bits`} />
          </div>
          <div>
            <h3 className="v-h3">Shares paid per block</h3>
            <Chart kind="bars" tone={1} points={recent.map((i) => ({ x: pack.from + i, y: pack.s[i]! }))} label="Shares paid by each of the latest blocks" xName="Block" yName="Shares" formatX={block} formatY={(y) => count(y)} />
          </div>
          <div>
            <h3 className="v-h3">Blocks won per simulation</h3>
            <dl className="v-kv">
              {per.flatMap(([id, k]) => [
                <dt key={`t${id}`}>{simIn(registry, id).name}</dt>,
                <dd key={`d${id}`}>
                  {count(k)} <span className="v-faint">({fixed((100 * k) / per.reduce((s, x) => s + x[1], 0), 1)} %)</span>
                </dd>,
              ])}
            </dl>
          </div>
        </div>
      </section>
      <section className="v-sec is-tight">
        <div className="v-cols">
          <div className="v-c6">
            <h2 className="v-h3">Network</h2>
            <Kv
              rows={[
                n && ["Chain", `${n.network}, id ${n.chain_id}`],
                n && ["Protocol version", String(n.protocol_version)],
                n && ["Transactions waiting", count(n.mempool_transactions)],
                network && ["Reorganisations seen", count(network.reorgs_seen)],
                network && ["Mean block time", `${fixed(network.mean_block_time_ms / 1000, 1)} s over ${count(network.window_blocks)} blocks`],
                ["Target block time", "120 s"],
              ]}
            />
            <p className="v-gap-s">
              <More href="/network">All network figures</More>
            </p>
          </div>
          <div className="v-c6">
            <h2 className="v-h3">Campaigns</h2>
            <p className="v-dim">A sponsorship adds draw weight to one simulation for a number of blocks. Half of what the sponsor sends is burned, the other half goes to the miners of the blocks won on it.</p>
            <p className="v-gap-s">{campaigns === null ? "The campaigns did not load." : campaigns.length === 0 ? "No campaign is running." : <More href="/campaigns">{`${campaigns.length} running`}</More>}</p>
          </div>
        </div>
      </section>
    </ChainView>
  );
}

export default async function Blocks({ searchParams }: { searchParams: Promise<{ before?: string }> }) {
  const { before } = await searchParams;
  const b = before && /^\d+$/.test(before) ? Number(before) : undefined;
  if (b === undefined) {
    const chain = await Chain();
    if (chain) return chain;
  }
  return (
    <>
      <PageHead crumbs={[{ label: "Overview", href: "/" }, { label: "Blocks", href: "/blocks" }, { label: "Older blocks" }]} title="Blocks" lede="Every block, newest first. Select a height to see its proof." />
      <div className="v-sec is-tight v-in">
      <Suspense key={before ?? "latest"} fallback={<RowsSkeleton label="Loading the blocks" rows={12} cols={8} />}>
        <List before={b} />
      </Suspense>
      </div>
    </>
  );
}
