// One table: its registry entry (public fields only), the AI model it trains with its learning curve, and the latest blocks it won.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { fetchAiHistory } from "@swanomaly/sdk/ai-history";
import { FAMILY_NAMES } from "@swanomaly/ui";
import { Stage } from "@swanomaly/ui/stage";
import { simOf } from "@swanomaly/ui/stage/sims";

import { AiModelPanel } from "@/components/ai-detail";
import { AiTableLearns } from "@/components/ai-explain";
import { AiLiveProvider } from "@/components/ai-live";
import { More, Stat, Strip } from "@/components/ui";
import { api, publicApiBase, serverFetch } from "@/lib/api";
import { drawShare, networkKind } from "@/lib/ai";
import { chainPack } from "@/lib/chain-index";
import { figure, short, utc } from "@/lib/format";
import { perTable, size } from "@/lib/pack";

import "@/components/ai.css";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ id: string }> }): Promise<Metadata> {
  return { title: `Table ${(await params).id}` };
}

export default async function TablePage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const client = api();
  const base = publicApiBase();
  const [tables, blocks, ai, chainId, history, pack] = await Promise.all([
    client.tables(),
    client.blocks({ limit: 100 }).catch(() => null),
    client.ai().catch(() => null),
    client
      .network()
      .then((n) => n.node?.chain_id ?? null)
      .catch(() => null),
    fetchAiHistory(process.env.SWANOMALY_API ?? base, serverFetch),
    chainPack().catch(() => null),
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
  const sim = simOf(t.table_id, t);
  const all = pack ? (perTable(pack).get(t.table_id) ?? 0) : null;
  return (
    <>
      <Stage scene={sim.kind === null ? { kind: "haze" } : { kind: "sim", sim: sim.kind, group: sim.group }} sceneKey={`table-${t.table_id}`} {...(sim.kind === null ? {} : { hint: "Animated illustration, not a simulation result." })}>
        <p className="v-over">
          {t.code}, {FAMILY_NAMES[t.family] ?? t.family}
          {net !== null && net !== "mainnet" ? `, ${net} data` : ""}
        </p>
        <h1 className="v-h1 is-md">{sim.name}</h1>
        {sim.about ? <p className="v-lede">{sim.about}</p> : null}
        <p className="v-gap-s">
          <span className={`v-state ${t.status === "active" && t.weight + t.sponsored_weight > 0 ? "is-ok" : ""}`}>{t.status === "active" && t.weight + t.sponsored_weight > 0 ? "In the draw" : ai?.models.some((m) => m.table_id === t.table_id && m.training_only) ? "Training only, never drawn" : "No longer drawn"}</span>
        </p>
      </Stage>
      <section className="v-sec is-tight">
        <Strip label="Simulation at a glance">
          {all === null ? null : <Stat value={figure(all)} label={pack!.from === 0 ? "blocks won since genesis" : `blocks won, last ${figure(size(pack!))}`} />}
          {won === null ? null : <Stat value={figure(won.length)} label={`in the last ${figure(blocks?.length ?? 0)} blocks`} />}
          <Stat value={share === null ? "0 %" : `${(share * 100).toFixed(1)} %`} label="chance to be drawn" />
          <Stat value={String(t.version)} label="version" />
          <Stat value={t.cost_class} label="cost class" />
        </Strip>
      </section>
      <div className="v-sec is-tight v-in ai-main">
        {sim.code && ai?.models.some((m) => m.table_id === t.table_id) ? (
          <p>
            <More href={`/ai/${t.code}`}>See inside its AI model</More>
          </p>
        ) : null}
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
    </>
  );
}
