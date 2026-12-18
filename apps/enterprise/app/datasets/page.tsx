// Datasets (§17.5): extracts through expiring signed links, with licence terms.
import type { Metadata } from "next";

import { datasetLink } from "@/app/actions";
import { Ledger, Notice, Problem, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date } from "@/lib/format";

export const metadata: Metadata = { title: "Datasets" };
export const dynamic = "force-dynamic";

type Dataset = { id: string; study: string; content: string; format: string; terms: string; bytes: number; created: number };

export default async function DatasetsPage({ searchParams }: { searchParams: Promise<{ done?: string; error?: string }> }) {
  const q = await searchParams;
  const list = await get<Dataset[]>("/v1/datasets");
  return (
    <>
      <Title intro="Extracts of your results in CSV. Each download link is signed and expires after one hour; the licence terms are in the file header. Parquet and NetCDF exports are not available yet.">
        Datasets
      </Title>
      <Notice done={q.done} error={q.error} />
      {list.ok ? (
        <Ledger
          head={["Content", "Study", "Format", "Size", "Created", "Licence", ""]}
          rows={list.data.map((d) => [
            d.content.replace("_", " "),
            d.study,
            d.format.toUpperCase(),
            `${d.bytes.toLocaleString("en-GB")} bytes`,
            date(d.created),
            <span key="t" className="text-12">
              {d.terms}
            </span>,
            <form key="l" action={datasetLink}>
              <input type="hidden" name="id" value={d.id} />
              <button type="submit" className="button">
                Download
              </button>
            </form>,
          ])}
          empty="No extracts yet. Build one from a study's results."
        />
      ) : (
        <Problem status={list.status} detail={list.detail} />
      )}
    </>
  );
}
