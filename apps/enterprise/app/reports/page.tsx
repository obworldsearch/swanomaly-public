// Reports (§17.5): reports built on study results and discovery-card releases, and schedules.
import type { Metadata } from "next";
import Link from "next/link";

import { createReport, createSchedule } from "@/app/actions";
import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date } from "@/lib/format";

export const metadata: Metadata = { title: "Reports" };
export const dynamic = "force-dynamic";

export default async function ReportsPage({ searchParams }: { searchParams: Promise<{ done?: string; error?: string }> }) {
  const q = await searchParams;
  const [reports, cards, schedules] = await Promise.all([
    get<{ id: string; title: string; created: number }[]>("/v1/reports"),
    get<{ id: string; table: string; received: number }[]>("/v1/report-cards"),
    get<{ id: string; title: string; every_days: number; next_at: number }[]>("/v1/report-schedules"),
  ]);
  return (
    <>
      <Title intro="Interactive reports with a PDF export and a methodology appendix. Build one from a study result (on the study page) or from a sealed result released to you.">Reports</Title>
      <Notice done={q.done} error={q.error} />
      {reports.ok ? (
        <Section title="Reports">
          <Ledger head={["Report", "Created", "PDF"]} rows={reports.data.map((r) => [<Link key={r.id} href={`/reports/${r.id}`}>{r.title}</Link>, date(r.created), <a key="pdf" href={`/reports/${r.id}/pdf`}>Download</a>])} empty="No reports yet." />
        </Section>
      ) : (
        <Problem status={reports.status} detail={reports.detail} />
      )}
      {cards.ok ? (
        <Section title="Sealed results released to you">
          <Ledger
            head={["Table", "Received", ""]}
            rows={cards.data.map((c) => [
              c.table,
              date(c.received),
              <form key={c.id} action={createReport}>
                <input type="hidden" name="kind" value="card" />
                <input type="hidden" name="id" value={c.id} />
                <button type="submit" className="button">
                  Build a report
                </button>
              </form>,
            ])}
            empty="No sealed result has been released to your organisation."
          />
        </Section>
      ) : null}
      {schedules.ok ? (
        <Section title="Schedules">
          <Ledger head={["Report", "Every", "Next run"]} rows={schedules.data.map((s) => [s.title, `${s.every_days} days`, date(s.next_at)])} empty="No schedules." />
          <form action={createSchedule} className="mt-12 grid max-w-[80ch] gap-12 md:grid-cols-2">
            <label className="field">
              <span>Source</span>
              <select name="kind">
                <option value="study">Study result</option>
                <option value="card">Sealed result release</option>
              </select>
            </label>
            <label className="field">
              <span>Study or release id</span>
              <input name="id" required pattern="[0-9a-f]{32}" />
            </label>
            <label className="field">
              <span>Title</span>
              <input name="title" required maxLength={200} />
            </label>
            <label className="field">
              <span>Every (days)</span>
              <input name="every_days" type="number" min={1} max={365} defaultValue={30} required />
            </label>
            <button type="submit" className="button self-start">
              Schedule
            </button>
          </form>
        </Section>
      ) : null}
    </>
  );
}
