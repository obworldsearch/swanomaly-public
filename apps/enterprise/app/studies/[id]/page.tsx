// A study (§17.5): status timeline, reviewers' notes, client-side encrypted upload, results
// workspace (exceedance, rare-event estimates, return levels, most severe events).
import type { Metadata } from "next";

import { createDataset, createReport, withdrawStudy } from "@/app/actions";
import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { INSIGHT_LABEL, STUDY_STEPS, date, num, prob, stateName } from "@/lib/format";

export const metadata: Metadata = { title: "Study" };
export const dynamic = "force-dynamic";

type Study = {
  id: string;
  title: string;
  model: string;
  state: string;
  timeline: [string, number][];
  notes: string[];
  uploaded: boolean;
  has_result: boolean;
};

type Result = {
  attempts: number;
  exceedance: { threshold: number; count: number; probability: number; lower: number; upper: number }[];
  ams: { threshold: number; probability: number; lower: number; upper: number; replicas: number }[];
  return_levels: { period: number; level: number; lower: number; upper: number }[];
  events: { rank: number; attempt: number; score: number; peak_step: number }[];
  methodology: string;
  label: string;
};

type Statement = { pcc: string; expires: number; key: { epoch: number } };

export default async function StudyPage({ params, searchParams }: { params: Promise<{ id: string }>; searchParams: Promise<{ done?: string; error?: string }> }) {
  const { id } = await params;
  const q = await searchParams;
  const s = await get<Study>(`/v1/studies/${encodeURIComponent(id)}`);
  if (!s.ok) return <Problem status={s.status} detail={s.detail} />;
  const study = s.data;
  const reached = new Set(study.timeline.map(([state]) => state));
  const result = study.has_result ? await get<Result>(`/v1/studies/${encodeURIComponent(id)}/results`) : null;
  const statement = study.state === "intake" ? await get<Statement>("/v1/pcc/statement") : null;
  return (
    <>
      <Title intro={`Template ${study.model}. Status: ${stateName(study.state)}.`}>{study.title}</Title>
      <Notice done={q.done} error={q.error} />
      <ol className="timeline mb-24" aria-label="Status timeline">
        {STUDY_STEPS.map(([k, label]) => (
          <li key={k} data-done={reached.has(k) ? "true" : "false"}>
            {label}
            {study.timeline.find(([state]) => state === k) ? ` · ${date(study.timeline.find(([state]) => state === k)?.[1] ?? 0)}` : ""}
          </li>
        ))}
        {study.state === "rejected" || study.state === "withdrawn" ? <li data-done="true">{stateName(study.state)}</li> : null}
      </ol>
      {study.notes.length > 0 ? (
        <Section title="Notes from the reviewers">
          {study.notes.map((n, i) => (
            <p key={i} className="mb-8 max-w-[80ch] text-14">
              {n}
            </p>
          ))}
        </Section>
      ) : null}
      {study.state === "intake" ? (
        <Section title="Upload your model and data">
          <p className="mb-8 max-w-[80ch] text-14">
            Your input is sealed on your own machine to the attested key of the Private Compute Cluster, so neither this portal nor anyone outside the cluster can read it. Save the
            current intake statement, check its attestation and seal your input with the Swanomaly client tool, then upload the sealed file through the API.
          </p>
          {statement?.ok ? (
            <p className="mb-8 text-14 text-text-secondary">
              Current statement: cluster {statement.data.pcc}, valid until {date(statement.data.expires)}.
            </p>
          ) : null}
          <pre className="overflow-x-auto rounded-sm border border-hairline p-12 font-mono text-12">
            {`GET /v1/pcc/statement > statement.json
swanomaly-enterprise seal --statement statement.json --measurement <accepted PCC build> \\
  --tenant <your tenant id> --object ${study.id} --kind study --input input.json --out sealed.bin
PUT /v1/studies/${study.id}/upload?statement=<statement hash printed by the tool>  (body: sealed.bin)`}
          </pre>
          <p className="mt-8 text-14">{study.uploaded ? "A sealed input was received and forwarded to the cluster." : "No sealed input received yet."}</p>
        </Section>
      ) : null}
      {result?.ok ? (
        <>
          <p className="mb-16 text-14 font-semibold">{INSIGHT_LABEL}</p>
          <Section title={`Exceedance probabilities (${result.data.attempts.toLocaleString("en-GB")} attempts)`}>
            <Ledger
              head={["Threshold", "Attempts above", "Probability", "95% interval"]}
              rows={result.data.exceedance.map((e) => [num(e.threshold), e.count.toLocaleString("en-GB"), prob(e.probability), `${prob(e.lower)} to ${prob(e.upper)}`])}
              empty="No thresholds."
            />
          </Section>
          {result.data.ams.length > 0 ? (
            <Section title="Rare-event estimates (adaptive multilevel splitting)">
              <Ledger
                head={["Threshold", "Probability", "95% interval", "Replicas"]}
                rows={result.data.ams.map((a) => [num(a.threshold), prob(a.probability), `${prob(a.lower)} to ${prob(a.upper)}`, String(a.replicas)])}
                empty=""
              />
            </Section>
          ) : null}
          <Section title="Return levels">
            <Ledger head={["Return period", "Level", "95% interval"]} rows={result.data.return_levels.map((l) => [num(l.period), num(l.level), `${num(l.lower)} to ${num(l.upper)}`])} empty="Too few attempts for return levels." />
          </Section>
          <Section title="Most severe simulated events">
            <Ledger head={["Rank", "Attempt", "Score", "Peak step"]} rows={result.data.events.slice(0, 10).map((e) => [String(e.rank), String(e.attempt), num(e.score), String(e.peak_step)])} empty="" />
          </Section>
          <Section title="Methodology">
            {result.data.methodology.split("\n\n").map((p, i) => (
              <p key={i} className="mb-8 max-w-[80ch] text-14">
                {p}
              </p>
            ))}
          </Section>
          <Section title="Use these results">
            <div className="flex flex-wrap gap-12">
              <form action={createReport}>
                <input type="hidden" name="kind" value="study" />
                <input type="hidden" name="id" value={study.id} />
                <button type="submit" className="button">
                  Build a report
                </button>
              </form>
              {["exceedance", "return_levels", "events"].map((c) => (
                <form key={c} action={createDataset}>
                  <input type="hidden" name="study" value={study.id} />
                  <input type="hidden" name="content" value={c} />
                  <button type="submit" className="button">
                    CSV extract: {c.replace("_", " ")}
                  </button>
                </form>
              ))}
            </div>
          </Section>
        </>
      ) : result ? (
        <Problem status={result.status} detail={result.detail} />
      ) : null}
      {!["results", "rejected", "withdrawn"].includes(study.state) ? (
        <form action={withdrawStudy}>
          <input type="hidden" name="id" value={study.id} />
          <button type="submit" className="button">
            Withdraw this study
          </button>
        </form>
      ) : null}
    </>
  );
}
