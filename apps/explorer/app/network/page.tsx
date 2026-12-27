// Network (§17.2): the distinct addresses the chain has shown and how that number grew (the showpiece), then block time,
// difficulty, share rate and orphaned blocks over the latest blocks, from public chain data. Nodes by region and client versions
// need a P2P crawler (not built yet) and are said to be unmeasured.
import type { Metadata } from "next";

import { Badge, EmptyState, StatTile } from "@swanomaly/ui/components";
import { t } from "@swanomaly/i18n";

import { Chart } from "@/components/Chart";
import { Crumbs } from "@/components/Crumbs";
import { NetAddresses } from "@/components/net-addresses";
import { api, publicApiBase } from "@/lib/api";
import { figure, utc } from "@/lib/format";
import { loadNetworkHistory } from "@/lib/net-load";
import { networkOfAddress, networkOfPrefix } from "@/lib/net-name";

import "../net.css";
import { LoadError } from "@/components/Phase";

export const metadata: Metadata = { title: "Network" };
export const dynamic = "force-dynamic";

/** Tenths as a decimal string, without floating-point formatting surprises. */
function tenths(numerator: number, denominator: number): string {
  const x = Math.round((numerator * 10) / denominator);
  return `${Math.floor(x / 10).toLocaleString("en-US")}.${x % 10}`;
}

export default async function NetworkPage() {
  const [result, history] = await Promise.all([
    api()
      .network()
      .then((n) => ({ n }))
      .catch((e: unknown) => ({ n: null, missing: e instanceof Error && "status" in e && (e as { status: number }).status === 404 })),
    loadNetworkHistory(),
  ]);
  const n = result.n;
  const net = (n?.node ? networkOfPrefix(n.node.network) : null) ?? networkOfAddress(history?.latest[0]?.address);
  const lead = n ? (
    <p className="t-lead">
      {t("explorer.network.intro", { count: n.window_blocks })}
      {net?.id === "testnet" ? " This is the testnet: its figures and its addresses (tswnm1) belong to the test network." : ""}
    </p>
  ) : null;
  const head = (
    <div>
      <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Network" }]} />
      <header className="ex-pagehead">
        <div>
          <h1 className="t-headline ex-eyebrow">
            {t("explorer.network.title")} {net ? <Badge tone="neutral">{net.label}</Badge> : null}
          </h1>
          {lead}
        </div>
      </header>
    </div>
  );
  if (!n) {
    return (
      <div className="ex-main ex-stack">
        {head}
        {"missing" in result && result.missing ? (
          <EmptyState title={t("explorer.network.empty")} icon="activity" headingLevel={2}>
            Statistics appear here once the chain has blocks.
          </EmptyState>
        ) : (
          <LoadError title="The network figures did not load" headingLevel={2}>
            The explorer could not reach the public API. Reload the page to try again.
          </LoadError>
        )}
      </div>
    );
  }
  const series = n.series;
  // The gap after the genesis block is not a measured interval (its time is a fixed constant of the chain), so it is left out.
  const gaps = series.slice(1).flatMap((b, i) => (series[i]!.height === 0 ? [] : [{ x: b.height, y: b.timestamp - series[i]!.timestamp }]));
  const known = n.window_blocks > 1;
  const perMinute = n.window_seconds > 0 ? tenths(n.window_shares * 60, n.window_seconds) : null;
  const first = series[0]?.height ?? n.height;
  const range = t("explorer.network.range", { from: first, to: n.height });
  const formatH = (h: number) => `#${figure(h)}`;
  return (
    <div className="ex-main ex-stack">
      {head}
      <NetAddresses initial={history} fallbackTotal={n.addresses_seen} apiBase={publicApiBase()} network={net} variant="page" />
      <section className="ex-figures ex-figures--page" aria-label="Network figures">
        <StatTile size="lg" label={t("explorer.network.height")} value={figure(n.height)} />
        <StatTile size="lg" label={t("explorer.network.blockTime")} value={known ? tenths(n.mean_block_time_ms, 1000) : null} unit="s" />
        <StatTile size="lg" label={t("explorer.network.difficulty")} value={n.difficulty_bits} unit="bits" />
        <StatTile size="lg" label={t("explorer.network.shareRate")} value={perMinute} unit="per minute" />
        <StatTile size="lg" label={t("explorer.network.orphans")} value={figure(n.reorgs_seen)} unit={n.reorgs_seen === 1 ? "reorganisation" : "reorganisations"} />
        <StatTile size="lg" label={t("explorer.network.peers")} value={n.node ? figure(n.node.peers) : null} unit={n.node ? undefined : t("explorer.network.nodeUnavailable")} />
        <StatTile size="lg" label="Sync protocol" value={n.node ? `v${n.node.protocol_version}` : null} unit={n.node?.protocol_version === 2 ? "cumulative work" : undefined} />
        <StatTile size="lg" label={t("explorer.network.mempool")} value={n.node ? figure(n.node.mempool_transactions) : null} />
      </section>
      <p className="card-note">
        {t("explorer.network.meanDifficulty", { bits: n.mean_difficulty_bits })}. {t("explorer.network.orphansValue", { count: n.reorgs_seen, since: utc(n.reorgs_since) })}.
      </p>
      <section aria-labelledby="charts" className="ex-charts">
        <h2 id="charts" className="sr-only">
          {range}
        </h2>
        <article className="card">
          <div className="card-head">
            <div>
              <h3 className="t-h2">{t("explorer.network.chartBlockTime")}</h3>
              <p className="card-note">{range}</p>
            </div>
          </div>
          <Chart kind="bars" tone={1} points={gaps} label={t("explorer.network.chartBlockTimeLabel")} xName="Block" yName="Seconds" formatX={formatH} formatY={(y) => `${figure(y)} s`} />
        </article>
        <article className="card">
          <div className="card-head">
            <div>
              <h3 className="t-h2">{t("explorer.network.chartDifficulty")}</h3>
              <p className="card-note">{range}</p>
            </div>
          </div>
          <Chart kind="line" tone={3} points={series.map((b) => ({ x: b.height, y: Number(b.difficulty_bits) }))} label={t("explorer.network.chartDifficultyLabel")} xName="Block" yName="Bits" formatX={formatH} formatY={(y) => `${y.toFixed(2)} bits`} />
        </article>
        <article className="card">
          <div className="card-head">
            <div>
              <h3 className="t-h2">{t("explorer.network.chartShares")}</h3>
              <p className="card-note">{range}</p>
            </div>
          </div>
          <Chart kind="bars" tone={2} points={series.map((b) => ({ x: b.height, y: b.shares }))} label={t("explorer.network.chartSharesLabel")} xName="Block" yName="Shares" formatX={formatH} formatY={(y) => figure(y)} />
        </article>
      </section>
      <section aria-labelledby="nodes" className="card ex-nodes">
        <h2 id="nodes" className="t-h2">
          {t("explorer.network.nodesTitle")}
        </h2>
        <p className="card-note">{t("explorer.network.nodesBody")}</p>
      </section>
    </div>
  );
}
