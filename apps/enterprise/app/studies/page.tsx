// Studies (§17.5): class R requests with policy screening, and the list of studies.
import type { Metadata } from "next";
import Link from "next/link";

import { requestStudy } from "@/app/actions";
import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { MODELS, PROHIBITED, date, stateName } from "@/lib/format";

export const metadata: Metadata = { title: "Studies" };
export const dynamic = "force-dynamic";

type Study = { id: string; title: string; model: string; state: string; created: number; has_result: boolean };

export default async function StudiesPage({ searchParams }: { searchParams: Promise<{ done?: string; error?: string }> }) {
  const q = await searchParams;
  const list = await get<Study[]>("/v1/studies");
  return (
    <>
      <Title intro="Private studies run only inside the Swanomaly Private Compute Cluster. Your model and data are sealed on your own machine; results reach your organisation only, after review and the founder's release.">
        Studies
      </Title>
      <Notice done={q.done} error={q.error} />
      {list.ok ? (
        <Section title="Your studies">
          <Ledger
            head={["Study", "Template", "Status", "Requested", "Results"]}
            rows={list.data.map((s) => [<Link key={s.id} href={`/studies/${s.id}`}>{s.title}</Link>, s.model, stateName(s.state), date(s.created), s.has_result ? "Available" : "Not yet"])}
            empty="No studies yet."
          />
        </Section>
      ) : (
        <Problem status={list.status} detail={list.detail} />
      )}
      <Section title="Request a study">
        <form action={requestStudy} className="flex max-w-[80ch] flex-col gap-12">
          <label className="field">
            <span>Title (seen by your organisation and the reviewers)</span>
            <input name="title" required maxLength={200} />
          </label>
          <label className="field">
            <span>Template</span>
            <select name="model" required>
              {MODELS.map(([k, label]) => (
                <option key={k} value={k}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          <fieldset className="flex flex-col gap-8">
            <legend className="font-display">Policy screening</legend>
            <p className="text-14 text-text-secondary">Tick any statement that applies. A request in any of these categories is refused.</p>
            {PROHIBITED.map(([k, question]) => (
              <label key={k} className="flex items-start gap-8 text-14">
                <input type="checkbox" name="prohibited" value={k} /> {question}
              </label>
            ))}
            <label className="flex items-start gap-8 text-14">
              <input type="checkbox" name="real_asset" value="yes" /> The model describes a real, identifiable asset (a specific grid, dam, network, portfolio or city).
            </label>
            <label className="flex items-start gap-8 text-14">
              <input type="checkbox" name="owner_authorised" value="yes" /> We own that asset or hold its owner&apos;s written authorisation.
            </label>
          </fieldset>
          <button type="submit" className="button self-start">
            Request the study
          </button>
        </form>
      </Section>
    </>
  );
}
