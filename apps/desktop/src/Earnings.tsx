// Earnings (§17.3): rebuilt from public chain data, with a CSV export. An amount that could not be read is shown as unknown,
// never as zero.
import { useMemo, useState } from "react";

import { t } from "@swanomaly/i18n";
import { dailyTotals, earningsCsv, short, utc, utcDay, type EarningKind, type EarningRow } from "@swanomaly/ui";
import { Amount, Button, EmptyState, StatTile, Table, type Column, formatAmount } from "@swanomaly/ui/components";

import { type EarningsData, type State, commands, message } from "./commands.ts";
import { rowsOf, summarise } from "./earnings-view.ts";
import { useLive } from "./live.tsx";
import { fileName } from "./seal-export.ts";
import { Card, ErrorNote, Loading, Page, Saved } from "./ui.tsx";
import { tableInfo } from "./table-view.ts";

const KINDS: EarningKind[] = ["share", "block"];
const SERIES: Record<EarningKind, { color: string; label: string }> = {
  share: { color: "var(--theme-data-1)", label: t("desktop.earnings.kind.share") },
  block: { color: "var(--theme-data-2)", label: t("desktop.earnings.kind.block") },
};

function DailyChart({ rows }: { rows: EarningRow[] }) {
  const days = useMemo(() => dailyTotals(rows).slice(-60), [rows]);
  if (days.length === 0) return null;
  const max = days.reduce((m, d) => (d.total > m ? d.total : m), 1n);
  const w = 720;
  const h = 168;
  const step = w / days.length;
  const scale = (v: bigint) => Number((v * BigInt(h - 12)) / max);
  return (
    <figure className="dk-chart">
      <svg viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" role="img" aria-label={t("desktop.earnings.chartLabel", { first: days[0]!.day, last: days.at(-1)!.day })} className="dk-chart__svg">
        {[0.25, 0.5, 0.75].map((f) => (
          <line key={f} x1="0" x2={w} y1={h * f} y2={h * f} stroke="var(--theme-hairline)" strokeWidth="1" strokeDasharray="2 5" vectorEffect="non-scaling-stroke" />
        ))}
        <line x1="0" x2={w} y1={h - 0.5} y2={h - 0.5} stroke="var(--theme-hairline)" strokeWidth="1" vectorEffect="non-scaling-stroke" />
        {days.map((d, i) => {
          let y = h;
          return KINDS.map((k) => {
            const bar = scale(d[k]);
            y -= bar;
            return bar > 0 ? <rect key={`${d.day}-${k}`} x={i * step + step * 0.15} width={Math.max(1, step * 0.7)} y={y} height={bar} rx="1" fill={SERIES[k].color} /> : null;
          });
        })}
      </svg>
      <figcaption className="dk-chart__legend">
        {KINDS.map((k) => (
          <span key={k}>
            <span className="dk-swatch" style={{ background: SERIES[k].color }} aria-hidden="true" />
            {SERIES[k].label}
          </span>
        ))}
        <span className="dk-chart__max">Tallest day {formatAmount(max, { decimals: 4 })}</span>
      </figcaption>
    </figure>
  );
}

export function EarningsScreen({ state }: { state: State }) {
  const L = useLive();
  const address = state.config.wallet_address ?? state.config.payout_address;
  const data: EarningsData | null = L.earnings;
  const [saved, setSaved] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<unknown>(null);
  const rows = useMemo(() => rowsOf(data) ?? [], [data]);
  if (!address) {
    return (
      <Page title={t("desktop.earnings.title")}>
        <EmptyState title="No address to read earnings from" icon="wallet" headingLevel={2}>
          {t("desktop.earnings.noAddress")}
        </EmptyState>
      </Page>
    );
  }
  const now = Math.floor(Date.now() / 1000);
  const sum = summarise(data, now);
  const exportCsv = () => {
    setSaveError(null);
    commands
      .exportFile({ name: fileName("swanomaly-earnings", short(address, 6).replace("…", "-"), utcDay(now)) + ".csv", text: earningsCsv(rows, address) })
      .then((r) => setSaved(r.path))
      .catch((e: unknown) => setSaveError(message(e)));
  };
  const tableName = (id: number) => tableInfo([id, 1])?.name ?? `Table ${id}`;
  const shareCols: Column<EarningsData["rewards"]["shares"][number]>[] = [
    { id: "h", header: t("common.height"), numeric: true, width: "7rem", cell: (s) => s.height.toLocaleString("en-US") },
    { id: "d", header: t("common.date"), cell: (s) => utc(s.timestamp) },
    { id: "s", header: t("desktop.earnings.kind.share"), cell: (s) => `${t("desktop.earnings.shareCount", { mine: s.shares, paid: s.paid })} · ${t("desktop.earnings.perShare", { amount: formatAmount(s.per_share) })}` },
    { id: "a", header: t("common.amount"), numeric: true, cell: (s) => <Amount value={s.amount} /> },
  ];
  const blockCols: Column<EarningsData["rewards"]["blocks"][number]>[] = [
    { id: "h", header: t("common.height"), numeric: true, width: "7rem", cell: (b) => b.height.toLocaleString("en-US") },
    { id: "d", header: t("common.date"), cell: (b) => utc(b.timestamp) },
    { id: "t", header: t("common.table"), cell: (b) => tableName(b.table_id) },
    { id: "a", header: t("common.amount"), numeric: true, cell: (b) => <Amount value={b.reward + (b.listing_reward ?? 0)} /> },
  ];
  return (
    <Page title={t("desktop.earnings.title")} subtitle={t("desktop.earnings.intro", { address: short(address, 8) })} scene={{ kind: "bell" }}>
      {L.earningsError && !data ? (
        <ErrorNote
          tone="warning"
          error={L.earningsError}
          action={
            <Button variant="secondary" size="sm" onClick={L.reloadEarnings}>
              Try again
            </Button>
          }
        />
      ) : null}
      <div className="dk-tiles dk-tiles--three" role="list" aria-label="Earnings">
        {(
          [
            [t("desktop.earnings.today"), sum.today],
            [t("desktop.earnings.week"), sum.week],
            [t("desktop.earnings.listed"), sum.total],
          ] as const
        ).map(([label, v]) => (
          <div key={label} role="listitem">
            <StatTile size="lg" label={label} value={v === null ? null : formatAmount(v, { decimals: 4, unit: false })} unit={v === null ? undefined : "SWNM"} loading={data === null && !L.earningsError} />
          </div>
        ))}
      </div>
      <p className="dk-muted dk-measure">{t("desktop.earnings.model")}</p>
      {!data && !L.earningsError ? <Loading label={t("common.loading")} height={240} /> : null}
      {data && rows.length === 0 ? (
        <EmptyState title="Nothing earned yet" icon="inbox" headingLevel={2}>
          Your blocks and paid shares appear here as soon as the chain records them.
        </EmptyState>
      ) : null}
      {data && rows.length > 0 ? (
        <>
          <Card title={t("desktop.earnings.chart")}>
            <DailyChart rows={rows} />
          </Card>
          <Card title={t("desktop.earnings.sharesTitle")}>
            <Table caption={t("desktop.earnings.sharesTitle")} hideCaption columns={shareCols} rows={data.rewards.shares} getRowId={(s) => String(s.height)} density="compact" maxHeight="20rem" empty={<p className="dk-muted">No share payouts yet.</p>} />
          </Card>
          <Card title={t("desktop.earnings.blocksTitle")}>
            <Table caption={t("desktop.earnings.blocksTitle")} hideCaption columns={blockCols} rows={data.rewards.blocks} getRowId={(b) => String(b.height)} density="compact" maxHeight="20rem" empty={<p className="dk-muted">No blocks yet.</p>} />
          </Card>
        </>
      ) : null}
      <Card title="Export">
        <div className="dk-row">
          <Button variant="secondary" onClick={exportCsv} disabled={rows.length === 0}>
            {t("desktop.earnings.export")}
          </Button>
          {saved ? <Saved>{t("desktop.earnings.exported", { path: saved })}</Saved> : null}
        </div>
        <p className="dk-muted">{t("desktop.earnings.csvNote")}</p>
        {saveError ? <ErrorNote error={saveError} /> : null}
      </Card>
    </Page>
  );
}
