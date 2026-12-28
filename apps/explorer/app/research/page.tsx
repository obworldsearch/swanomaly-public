// Research, overview: the searched sky, the seven subjects with where each stands, and what the star search can and cannot see.
import type { Metadata } from "next";
import Link from "next/link";

import { Stage } from "@swanomaly/ui/stage";

import { ResearchDown, ResearchTabs } from "@/components/research";
import { Head, Meter, More } from "@/components/ui";
import { OUTCOMES, pilotStats, pilotTest, results, sky } from "@/lib/research";
import { SUBJECTS } from "@/lib/subjects";
import { count, plural } from "@/lib/view";

export const metadata: Metadata = { title: "Research", description: "The research beside the chain: seven subjects on public data, with the failures next to the results. No discovery yet." };
export const dynamic = "force-dynamic";

export default async function ResearchOverview() {
  const [stars, stats, test, all] = await Promise.all([sky(), pilotStats(), pilotTest(), results()]);
  const most = stats ? Math.max(1, ...OUTCOMES.map((o) => stats.categories[o] ?? 0)) : 1;
  return (
    <>
      <Stage
        scene={stars ? { kind: "sky", stars } : { kind: "haze" }}
        sceneKey={`sky-${stars?.length ?? 0}`}
        zoom={stars !== null}
        {...(stars ? { hint: `The ${count(stars.length)} real stars searched, at their place in the sky. Warm: a known object was found again. Select a star.` } : {})}
      >
        <h1 className="v-h1">{stats ? `${count(stats.stars)} stars, one honest answer.` : "One honest answer."}</h1>
        <p className="v-lede">No discovery yet. This programme reads real public data, writes its rules before looking, and shows its failures next to its results.</p>
      </Stage>
      <ResearchTabs at="/research" />
      <section className="v-sec" aria-labelledby="subjects">
        <Head id="subjects" title="Seven subjects" />
        <div className="v-list">
          {SUBJECTS.map((s) => (
            <Link key={s.code} href={`/research/topic/${s.code}`}>
              <div>
                <h3 className="v-h3">{s.name}</h3>
                {all ? (
                  <p className="v-small v-faint">
                    {plural(all.found.filter((r) => r.domain === s.code).length, "result")}, {plural(all.failed.filter((r) => r.domain === s.code).length, "failure")} shown
                  </p>
                ) : null}
              </div>
              <div>
                <span className="v-list__k">Looking for</span>
                {s.looks}
              </div>
              <div>
                <span className="v-list__k">Found so far</span>
                {s.found}
              </div>
              <span className={`v-state ${s.tone ? `is-${s.tone}` : ""}`}>{s.status}</span>
            </Link>
          ))}
        </div>
        <p className="v-small v-faint v-gap-s">No result has been validated scientifically or reviewed by a person.</p>
      </section>
      {stats ? (
        <section className="v-sec is-tight">
          <div className="v-cols">
            <div className="v-c7">
              <h2 className="v-h3">What became of the {count(stats.signals)} star signals</h2>
              <div className="v-tbl v-gap-s">
                <table>
                  <caption className="sr-only">Star signals by outcome</caption>
                  <thead>
                    <tr>
                      <th scope="col">Outcome</th>
                      <th scope="col" className="v-hide-s">
                        Against the largest
                      </th>
                      <th scope="col" className="is-num">
                        Signals
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {OUTCOMES.map((o) => (
                      <tr key={o}>
                        <td className="is-wrap">{stats.names[o] ?? o}</td>
                        <td className="v-hide-s">
                          <Meter part={(stats.categories[o] ?? 0) / most} />
                        </td>
                        <td className="is-num">{count(stats.categories[o] ?? 0)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
            <div className="v-c5">
              {test ? (
                <>
                  <h2 className="v-h3">Would it see a planet?</h2>
                  <p className="v-dim">
                    {count(test.hidden)} artificial transits were hidden in real light curves. The search recovered {count(test.recovered)}, and {count(test.passed)} also passed every check.
                  </p>
                  <h2 className="v-h3 v-gap-s">Does it invent them?</h2>
                  <p className="v-dim">
                    The same search on light turned upside down, where no planet can be, leaves {count(test.inverted)} survivors, against {count(test.real)} on real light. So nothing here is called a candidate.
                  </p>
                </>
              ) : null}
              <p className="v-gap-s">
                <More href="/research/signals">Browse every signal</More>
              </p>
            </div>
          </div>
        </section>
      ) : (
        <ResearchDown what="The star search" />
      )}
    </>
  );
}
