// One research subject: where it stands, its charts, its results and failures in the words of the study, its limits and its data.
import type { Metadata } from "next";
import { notFound } from "next/navigation";

import { Stage } from "@swanomaly/ui/stage";

import { FailureLine, FindingLine, ResearchDown, ResearchTabs } from "@/components/research";
import { StudyChart } from "@/components/StudyChart";
import { Kv, More, Stat, Strip } from "@/components/ui";
import { results, sky, study } from "@/lib/research";
import { subjectOf } from "@/lib/subjects";
import { count, plural } from "@/lib/view";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ code: string }> }): Promise<Metadata> {
  const s = subjectOf((await params).code);
  return s ? { title: s.name, description: s.looks } : {};
}

export default async function Topic({ params }: { params: Promise<{ code: string }> }) {
  const s = subjectOf((await params).code);
  if (!s) notFound();
  const [d, all, stars] = await Promise.all([study(s.code), results(), s.sim === null ? sky() : null]);
  const found = all?.found.filter((r) => r.domain === s.code) ?? [];
  const failed = all?.failed.filter((r) => r.domain === s.code) ?? [];
  return (
    <>
      <Stage
        scene={s.sim === null ? (stars ? { kind: "sky", stars } : { kind: "haze" }) : { kind: "sim", sim: s.sim, group: s.group }}
        sceneKey={`topic-${s.code}`}
        hint={s.sim === null ? "The stars searched. Select one." : "Animated illustration, not a result."}
      >
        <p className="v-over">
          <span className={`v-state ${s.tone ? `is-${s.tone}` : ""}`}>{s.status}</span>
        </p>
        <h1 className="v-h1">{s.name}</h1>
        <p className="v-lede">{s.looks}</p>
        <p className="v-lede">
          <b>{s.found}</b>
        </p>
      </Stage>
      <ResearchTabs />
      {d ? (
        <>
          <section className="v-sec">
            <Strip label="Study at a glance">
              <Stat value={count(found.length)} label={found.length === 1 ? "result" : "results"} />
              <Stat value={count(failed.length)} label="failures shown" />
              <Stat value={count(d.tests.passed)} label={d.tests.failed ? `software tests passed, ${count(d.tests.failed)} failed` : "software tests passed"} />
              <Stat value={count(d.charts.length)} label={d.charts.length === 1 ? "chart" : "charts"} />
              <Stat value={d.updated} label="last updated" />
            </Strip>
          </section>
          <section className="v-sec is-tight" aria-labelledby="charts">
            <h2 className="v-h2" id="charts">
              Charts
            </h2>
            {d.withheld ? <p className="v-dim v-gap-s">{d.withheld}</p> : null}
            {d.charts.length ? (
              <div className="v-charts v-gap-s">
                {d.charts.slice(0, 6).map((c) => (
                  <StudyChart key={c.title} chart={c} />
                ))}
              </div>
            ) : d.withheld ? null : (
              <p className="v-dim v-gap-s">This study has no chart.</p>
            )}
            {d.charts.length > 6 ? (
              <details className="v-fold v-gap-s">
                <summary>
                  <span>The {plural(d.charts.length - 6, "other chart")}</span>
                </summary>
                <div className="v-charts v-gap-s">
                  {d.charts.slice(6).map((c) => (
                    <StudyChart key={c.title} chart={c} />
                  ))}
                </div>
              </details>
            ) : null}
          </section>
        </>
      ) : (
        <ResearchDown what="The study" />
      )}
      {all ? (
        <>
          <section className="v-sec is-tight" aria-labelledby="found">
            <h2 className="v-h2" id="found">
              Results
            </h2>
            <div className="v-gap-s">{found.length ? found.map((r) => <FindingLine key={r.id} r={r} subject={false} />) : <p className="v-dim">None.</p>}</div>
          </section>
          <section className="v-sec is-tight" aria-labelledby="failed">
            <h2 className="v-h2" id="failed">
              What failed
            </h2>
            <div className="v-gap-s">{failed.length ? failed.map((r, i) => <FailureLine key={i} r={r} subject={false} />) : <p className="v-dim">Nothing listed.</p>}</div>
          </section>
        </>
      ) : null}
      {d ? (
        <section className="v-sec is-tight">
          <div className="v-cols">
            <div className="v-c6">
              <h2 className="v-h3">Status</h2>
              <Kv rows={[["Figures", d.verdict.text], ["Run again", d.verdict.again], ["Science", d.verdict.science], ["Module", d.verdict.module], ["Reproduce it", d.reproduce, true]]} />
            </div>
            <div className="v-c6">
              <h2 className="v-h3">What limits it</h2>
              {d.limits.length ? (
                <ul className="v-more-list v-gap-s">
                  {d.limits.map((t, i) => (
                    <li key={i}>{t}</li>
                  ))}
                </ul>
              ) : (
                <p className="v-dim">Nothing listed.</p>
              )}
            </div>
            <div className="v-c6">
              <h2 className="v-h3">What was done</h2>
              <ul className="v-more-list v-gap-s">
                {d.done.map((t, i) => (
                  <li key={i}>{t}</li>
                ))}
              </ul>
            </div>
            <div className="v-c6">
              <h2 className="v-h3">Data used</h2>
              <ul className="v-more-list v-gap-s">
                {d.data.slice(0, 14).map((s, i) => (
                  <li key={i}>
                    {s.name}
                    <small>{s.licence}</small>
                  </li>
                ))}
              </ul>
              <p className="v-gap-s">
                <More href="/research/sources">All sources</More>
              </p>
            </div>
          </div>
        </section>
      ) : null}
    </>
  );
}
