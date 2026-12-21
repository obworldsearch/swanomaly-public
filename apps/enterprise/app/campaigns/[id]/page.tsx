// A campaign (§17.5): live dashboard of draws, blocks and shares from public chain data, and the
// results timeline (discovery-card releases on the table).
import { segment } from "@/lib/path";
import type { Metadata } from "next";

import { Ledger, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date, swnm } from "@/lib/format";

export const metadata: Metadata = { title: "Campaign" };
export const dynamic = "force-dynamic";

type Detail = {
  campaign: { table: string; duration_blocks: number; budget: number; state: string; tx: string | null; start_height: number | null; history: [string, number][] };
  dashboard: { sponsored_weight: number; blocks: number; shares: number; latest_heights: number[]; blocks_remaining: number | null } | null;
  results: { id: string; received: number }[];
};

export default async function CampaignPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const r = await get<Detail>(`/v1/campaigns/${segment(id)}`);
  if (!r.ok) return <Problem status={r.status} detail={r.detail} />;
  const { campaign: c, dashboard: d, results } = r.data;
  return (
    <>
      <Title intro={`${swnm(c.budget)} over ${c.duration_blocks.toLocaleString("en-GB")} blocks. Status: ${c.state.replaceAll("_", " ")}.`}>Campaign on {c.table}</Title>
      <Section title="Progress">
        <Ledger head={["Step", "Date"]} rows={c.history.map(([s, at]) => [s.replaceAll("_", " "), date(at)])} empty="" />
        {c.tx ? <p className="mt-8 break-all font-mono text-12">SponsorTable transaction {c.tx} at height {c.start_height}</p> : null}
      </Section>
      {d ? (
        <Section title="Live dashboard (public chain data)">
          <div className="grid gap-16 md:grid-cols-4">
            {[
              ["Blocks drawn on the table", d.blocks],
              ["Shares in those blocks", d.shares],
              ["Sponsored weight now", d.sponsored_weight],
              ["Blocks remaining", d.blocks_remaining ?? 0],
            ].map(([label, v]) => (
              <div key={String(label)} className="rounded-sm border border-hairline p-16">
                <div className="font-display text-28">{Number(v).toLocaleString("en-GB")}</div>
                <div className="text-14 text-text-secondary">{label}</div>
              </div>
            ))}
          </div>
        </Section>
      ) : (
        <p className="mb-16 text-14 text-text-secondary">The dashboard starts when the campaign is live on-chain.</p>
      )}
      <Section title="Results timeline">
        <Ledger head={["Release", "Received"]} rows={results.map((x) => [x.id, date(x.received)])} empty="No sealed result released to you on this table yet." />
      </Section>
    </>
  );
}
