// Brain insights (§17.5): early-warning dashboards and similarity search for licensed tables. The
// Brain serves curated outputs only (§14.5); until it serves your licensed tables this screen shows
// your licence state.
import type { Metadata } from "next";

import { Problem, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { INSIGHT_LABEL } from "@/lib/format";

export const metadata: Metadata = { title: "Brain insights" };
export const dynamic = "force-dynamic";

export default async function InsightsPage() {
  const list = await get<{ table: string }[]>("/v1/catalog/tables");
  if (!list.ok) return <Problem status={list.status} detail={list.detail} />;
  return (
    <>
      <Title intro={INSIGHT_LABEL}>Brain insights</Title>
      <p className="max-w-[80ch] text-14">
        {list.data.length === 0
          ? "Brain insights cover licensed tables. Your organisation has no table licence yet."
          : `Early-warning dashboards and similarity search are not yet served for ${list.data.map((l) => l.table).join(", ")}. They appear here when the Swanomaly Brain publishes curated outputs for your licensed tables.`}
      </p>
    </>
  );
}
