// One table: its registry entry (public fields only) and the latest blocks it won.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { Badge, StatTile } from "@swanomaly/ui/components";

import { Crumbs } from "@/components/Crumbs";
import { api } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { figure, short, utc } from "@/lib/format";
import { FAMILY_NAMES } from "@swanomaly/ui";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  return { title: `Table ${(await params).id}` };
}

export default async function TablePage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const client = api();
  const [tables, blocks] = await Promise.all([client.tables(), client.blocks({ limit: 100 }).catch(() => null)]);
  const t = tables.find((x) => String(x.table_id) === id || x.code === id.toUpperCase());
  if (!t) notFound();
  const won = blocks?.filter((b) => b.table_id === t.table_id) ?? null;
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
    <div className="ex-main ex-stack">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Tables", href: "/tables" }, { label: t.code }]} />
        <header className={`ex-pagehead ${famClass(t.table_id)}`}>
          <div>
            <p className="t-eyebrow">
              <span className="fchip">{FAMILY_NAMES[t.family] ?? t.family}</span>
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
        <StatTile size="lg" label="Version" value={String(t.version)} />
        <StatTile size="lg" label="Cost class" value={t.cost_class} />
        <StatTile size="lg" label="Weight" value={figure(t.weight + t.sponsored_weight)} />
      </section>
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
