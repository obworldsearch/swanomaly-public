// One table: its registry entry (public fields only), the AI model it trains with its learning curve, and the latest blocks it won.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { Badge, StatTile } from "@swanomaly/ui/components";
import { fetchAiHistory } from "@swanomaly/sdk/ai-history";
import { FAMILY_NAMES } from "@swanomaly/ui";

import { AiModelPanel } from "@/components/ai-detail";
import { AiTableLearns } from "@/components/ai-explain";
import { AiLiveProvider } from "@/components/ai-live";
import { Crumbs } from "@/components/Crumbs";
import { api, publicApiBase, serverFetch } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { drawShare, networkKind } from "@/lib/ai";
import { figure, short, utc } from "@/lib/format";

import "@/components/ai.css";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  return { title: `Table ${(await params).id}` };
}

export default async function TablePage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const client = api();
  const base = publicApiBase();
  const [tables, blocks, ai, chainId, history] = await Promise.all([
    client.tables(),
    client.blocks({ limit: 100 }).catch(() => null),
    client.ai().catch(() => null),
    client
      .network()
      .then((n) => n.node?.chain_id ?? null)
      .catch(() => null),
    fetchAiHistory(process.env.SWANOMALY_API ?? base, serverFetch),
  ]);
  const t = tables.find((x) => String(x.table_id) === id || x.code === id.toUpperCase());
  if (!t) notFound();
  const net = networkKind(chainId === null ? null : { node: { chain_id: chainId } });
  const won = blocks?.filter((b) => b.table_id === t.table_id) ?? null;
  const active = tables.filter((x) => x.status === "active");
  const share = t.status === "active" ? drawShare(t.weight + t.sponsored_weight, active.map((x) => x.weight + x.sponsored_weight)) : null;
  const rows: Array<[string, string]> = [
    ["Table id", String(t.table_id)],
    ["Public name", t.name],
    ["Family", FAMILY_NAMES[t.family] ?? t.family],
    ["Version", String(t.version)],
    ["Cost class", t.cost_class],
    ["Weight", `${figure(t.weight)} + ${figure(t.sponsored_weight)} sponsored`],
    ["Activation height", figure(t.activation_height)],
  ];
  return (
    <div className="ex-main ai-main">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Tables", href: "/tables" }, { label: t.code }]} />
        <header className={`ex-pagehead ai-tablehead ${famClass(t.table_id)}`}>
          <div>
            <p className="t-eyebrow">
              <span className="fchip">{FAMILY_NAMES[t.family] ?? t.family}</span>
              {net !== null && net !== "mainnet" ? <span className="ai-nettag"> {net} data</span> : null}
            </p>
            <h1 className="t-headline">{t.name}</h1>
            <p className="t-mono t-muted">{t.code}</p>
          </div>
          <Badge tone={t.status === "active" ? "success" : "neutral"} dot>
            {t.status}
          </Badge>
        </header>
      </div>
      <section className="ex-figures ex-figures--page" aria-label="Table at a glance">
        <StatTile size="lg" label="Blocks won" value={won === null ? null : figure(won.length)} unit={won === null ? undefined : `in the last ${figure(blocks?.length ?? 0)} blocks`} />
        <StatTile size="lg" label="Draw share" value={share === null ? null : `${(share * 100).toFixed(1)} %`} unit={share === null ? "not drawn" : "of the blocks"} />
        <StatTile size="lg" label="Version" value={String(t.version)} />
        <StatTile size="lg" label="Cost class" value={t.cost_class} />
      </section>
      <AiLiveProvider apiBase={base} ai={ai} history={history} tables={tables} netChainId={chainId}>
        <AiModelPanel tableId={t.table_id} code={t.code} />
      </AiLiveProvider>
      <AiTableLearns code={t.code} net={net} />
      <div className="ex-grid-2">
        <section className="card" aria-labelledby="entry-h">
          <div className="card-head">
            <h2 id="entry-h" className="t-h2">
              Registry entry
            </h2>
          </div>
          <dl className="facts">
            {rows.map(([k, v]) => (
              <div key={k}>
                <dt>{k}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>
        </section>
        <section className="card" aria-labelledby="won-h">
          <div className="card-head">
            <h2 id="won-h" className="t-h2">
              Latest blocks won
            </h2>
          </div>
          {won === null ? (
            <p className="ex-unknown">Unavailable: the API did not answer.</p>
          ) : won.length === 0 ? (
            <p className="card-note">This table won no block in the last {figure(blocks?.length ?? 0)} blocks.</p>
          ) : (
            <ul className="ex-won" role="list">
              {won.slice(0, 8).map((b) => (
                <li key={b.height}>
                  <Link href={`/block/${b.height}`} className="ex-won__row">
                    <span className="t-cell-id">{figure(b.height)}</span>
                    <span className="t-mono t-muted">{short(b.hash, 8)}</span>
                    <time className="t-muted" dateTime={new Date(b.timestamp * 1000).toISOString()}>
                      {utc(b.timestamp)}
                    </time>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </div>
  );
}
