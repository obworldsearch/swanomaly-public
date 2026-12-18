// Interactive report viewer (§17.5): sections, tables and the methodology appendix, with the PDF.
import type { Metadata } from "next";

import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date } from "@/lib/format";

export const metadata: Metadata = { title: "Report" };
export const dynamic = "force-dynamic";

type Report = { id: string; title: string; created: number; label: string; sections: { heading: string; paragraphs: string[]; table: string[][] }[] };

export default async function ReportPage({ params, searchParams }: { params: Promise<{ id: string }>; searchParams: Promise<{ done?: string; error?: string }> }) {
  const { id } = await params;
  const q = await searchParams;
  const r = await get<Report>(`/v1/reports/${encodeURIComponent(id)}`);
  if (!r.ok) return <Problem status={r.status} detail={r.detail} />;
  const report = r.data;
  return (
    <>
      <Title intro={`Created ${date(report.created)}.`}>{report.title}</Title>
      <Notice done={q.done} error={q.error} />
      <p className="mb-16 text-14 font-semibold">{report.label}</p>
      <p className="mb-24">
        <a className="button" href={`/reports/${report.id}/pdf`}>
          Download PDF
        </a>
      </p>
      {report.sections.map((s) => (
        <Section key={s.heading} title={s.heading}>
          {s.paragraphs.map((p, i) => (
            <p key={i} className="mb-8 max-w-[80ch] text-14">
              {p}
            </p>
          ))}
          {s.table.length > 1 ? <Ledger head={s.table[0] ?? []} rows={s.table.slice(1)} empty="" /> : null}
        </Section>
      ))}
    </>
  );
}
