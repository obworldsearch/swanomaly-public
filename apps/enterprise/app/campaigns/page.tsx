// Campaigns (§17.5, §15.3): list and creation wizard (public table, duration, budget, estimated
// draws once ordered).
import type { Metadata } from "next";
import Link from "next/link";

import { orderCampaign } from "@/app/actions";
import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { swnm } from "@/lib/format";

export const metadata: Metadata = { title: "Campaigns" };
export const dynamic = "force-dynamic";

type Campaign = { id: string; table: string; duration_blocks: number; budget: number; state: string; estimate: { expected_extra_draws: number } | null };

export default async function CampaignsPage({ searchParams }: { searchParams: Promise<{ done?: string; error?: string }> }) {
  const q = await searchParams;
  const list = await get<Campaign[]>("/v1/campaigns");
  return (
    <>
      <Title intro="Sponsor a public table for a period. After you sign the order and the payment is confirmed, the Swanomaly treasury funds the campaign on-chain; results reach you after the review pipeline and safety clearance.">
        Campaigns
      </Title>
      <Notice done={q.done} error={q.error} />
      {list.ok ? (
        <Section title="Your campaigns">
          <Ledger
            head={["Table", "Duration (blocks)", "Budget", "Status", "Estimated extra draws"]}
            rows={list.data.map((c) => [
              <Link key={c.id} href={`/campaigns/${c.id}`}>{c.table}</Link>,
              c.duration_blocks.toLocaleString("en-GB"),
              swnm(c.budget),
              c.state.replaceAll("_", " "),
              c.estimate ? c.estimate.expected_extra_draws.toLocaleString("en-GB") : "not estimated",
            ])}
            empty="No campaigns yet."
          />
        </Section>
      ) : (
        <Problem status={list.status} detail={list.detail} />
      )}
      <Section title="Order a campaign">
        <form action={orderCampaign} className="grid max-w-[80ch] gap-12 md:grid-cols-2">
          <label className="field">
            <span>Table code (for example ATM-11)</span>
            <input name="table" required pattern="[A-Za-z]{3}-[0-9]{2}" />
          </label>
          <label className="field">
            <span>Table id</span>
            <input name="table_id" type="number" min={1} required />
          </label>
          <label className="field">
            <span>Duration in blocks (720 to 262,800)</span>
            <input name="duration_blocks" type="number" min={720} max={262800} required />
          </label>
          <label className="field">
            <span>Budget in SWNM</span>
            <input name="budget_swnm" type="number" min={0.00000001} step="any" required />
          </label>
          <button type="submit" className="button self-start">
            Order
          </button>
        </form>
      </Section>
    </>
  );
}
