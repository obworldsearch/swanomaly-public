// Catalog (§17.5): licensed tables. Exceedance curves, return levels and event galleries of a
// licensed table arrive as extracts once the table is signed and calibrated (G2).
import type { Metadata } from "next";

import { Ledger, Problem, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date } from "@/lib/format";

export const metadata: Metadata = { title: "Catalog" };
export const dynamic = "force-dynamic";

export default async function CatalogPage() {
  const list = await get<{ table: string; terms: string; until: number }[]>("/v1/catalog/tables");
  return (
    <>
      <Title intro="Tables your organisation licenses. Curves, return levels with confidence intervals and event galleries are delivered for licensed tables once their calibration is published to you.">
        Catalog
      </Title>
      {list.ok ? (
        <Ledger head={["Table", "Licence terms", "Until"]} rows={list.data.map((l) => [l.table, l.terms, date(l.until)])} empty="Your organisation has no table licence yet. Ask your Swanomaly contact for a quote." />
      ) : (
        <Problem status={list.status} detail={list.detail} />
      )}
    </>
  );
}
