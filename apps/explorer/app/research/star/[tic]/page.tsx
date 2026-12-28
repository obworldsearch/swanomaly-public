// One searched star: a drawing of what its light suggests, the measured light itself, every check, and what became of each signal.
import type { Metadata } from "next";
import { notFound } from "next/navigation";

import { PagedRows } from "@/components/Paged";
import { ResearchDown, ResearchTabs } from "@/components/research";
import { StarScene } from "@/components/StarScene";
import { StudyChart } from "@/components/StudyChart";
import { Kv, More } from "@/components/ui";
import { pilotStats, signalDetail, signalId, signals, sky } from "@/lib/research";
import { count, fixed } from "@/lib/view";

export const dynamic = "force-dynamic";

const SAY: Record<string, string> = {
  known_object: "It matches an object already in public catalogues, so it is not new.",
  known_false_positive: "It matches an entry that catalogues list as a false positive, so what is drawn here is not taken for a planet.",
  below_threshold: "It is too weak to count as a signal.",
  not_physical: "It is not a real measurement: the light left after correction is close to zero.",
  artefact_rejected: "It was set aside as an instrument effect.",
  other_rejected: "It failed the checks and was set aside.",
  passed_not_candidate: "It passed the checks, but the method's own control failed, so it is not called a candidate.",
};

export async function generateMetadata({ params }: { params: Promise<{ tic: string }> }): Promise<Metadata> {
  const { tic } = await params;
  return /^\d{1,12}$/.test(tic) ? { title: `Star TIC ${tic}` } : {};
}

export default async function StarPage({ params }: { params: Promise<{ tic: string }> }) {
  const { tic } = await params;
  if (!/^\d{1,12}$/.test(tic)) notFound();
  const n = Number(tic);
  const [stars, all, stats] = await Promise.all([sky(), signals(), pilotStats()]);
  if (!stars || !all) {
    return (
      <div className="v-gap">
        <ResearchDown what="This star" />
      </div>
    );
  }
  const place = stars.find((s) => s[3] === n);
  const list = all.filter((s) => s[0] === n).sort((a, b) => b[6] - a[6]);
  if (!place && list.length === 0) notFound();
  const s = list[0];
  const d = s ? await signalDetail(signalId(s)) : null;
  const outcome = s?.[8] ?? "";
  const named = (o: string) => stats?.names[o] ?? o.replace(/_/g, " ");
  const real = s !== undefined && s[5] > 0 && s[5] < 0.5 && outcome !== "not_physical";
  return (
    <>
      <StarScene teff={d?.star.teff ?? null} hours={real ? s[4] : null} depth={real ? s[5] : 0}>
        <p className="v-over">
          <span className="v-state">{s ? named(outcome) : "No signal"}</span>
        </p>
        <h1 className="v-h1 is-md">TIC {tic}</h1>
        <p className="v-lede">
          {real ? `Its light dips by ${fixed(s[5] * 100, 2)} % for about ${fixed(s[4], 1)} hours, every ${fixed(s[3], 2)} days. ` : ""}
          {s ? (SAY[outcome] ?? "") : "The search found nothing above its threshold in the light of this star."}
        </p>
        <div className="v-btns">
          <a className="v-btn is-primary" href={d ? "#light" : "#star"}>
            {d ? "See the real light" : "See the star"}
          </a>
        </div>
      </StarScene>
      <ResearchTabs />
      {d ? (
        <section className="v-sec" id="light">
          <h2 className="sr-only">The light of this star</h2>
          <div className="v-charts">
            <StudyChart chart={{ title: "Real light, folded on the period", kind: "scatter", x: "hours from the middle of the dip", y: "Relative brightness", series: [{ name: "Brightness", x: d.folded[0], y: d.folded[1] }] }} />
            <StudyChart chart={{ title: "The whole observation", kind: "scatter", x: "days", y: "Relative brightness", series: [{ name: "Brightness", x: d.curve[0], y: d.curve[1] }] }} />
          </div>
          <p className="v-small v-faint v-gap-s">These two charts are the measurement, from NASA&apos;s TESS telescope. {d.sentence}</p>
        </section>
      ) : s ? (
        <ResearchDown what="The light of this star" />
      ) : null}
      <section className="v-sec is-tight" id="star">
        <div className="v-cols">
          <div className="v-c6">
            <h2 className="v-h3">The star</h2>
            <Kv
              rows={[
                ["Catalogue number", `TIC ${tic}`],
                place && ["Position", `${fixed(place[0], 2)}°, ${fixed(place[1], 2)}°`],
                d?.star.teff ? ["Temperature", `${count(d.star.teff)} K`] : null,
                d?.star.radius ? ["Radius", `${fixed(d.star.radius, 2)} times the Sun`] : null,
                d?.star.tmag ? ["Brightness", `TESS magnitude ${fixed(d.star.tmag, 2)}`] : null,
                d && ["Light curve file", d.file, true],
                d && ["Reproduce", d.reproduce, true],
              ]}
            />
            <h2 className="v-h3 v-gap">Signals on this star</h2>
            <PagedRows
              caption="Signals on this star"
              empty="None above the threshold."
              heads={[{ head: "Signal" }, { head: "Outcome", wrap: true }, { head: "Period, days", num: true }, { head: "Signal to noise", num: true }]}
              rows={list.map((x) => ({ key: signalId(x), cells: [<span key="i" className="v-mono">{`s${x[1]}-${x[2]}`}</span>, named(x[8]), fixed(x[3], 4), fixed(x[6], 1)] }))}
            />
          </div>
          {d ? (
            <div className="v-c6">
              <h2 className="v-h3">
                Checks: {count(d.tally.pass)} passed, {count(d.tally.fail)} failed, {count(d.tally.unknown)} unknown
              </h2>
              {d.criteria.map((c) => (
                <details key={c.name} className="v-fold">
                  <summary>
                    <span>{c.name}</span>
                    <span className={`v-state ${c.result === "pass" ? "is-ok" : c.result === "fail" ? "is-no" : ""}`}>{c.result === "pass" ? "passed" : c.result === "fail" ? "failed" : "unknown"}</span>
                  </summary>
                  <div className="v-fold__body">
                    <p>{c.rule}</p>
                    {c.value === null ? null : (
                      <p>
                        Measured: {typeof c.value === "number" ? Number(c.value.toPrecision(5)) : c.value} {c.unit ?? ""}
                      </p>
                    )}
                  </div>
                </details>
              ))}
            </div>
          ) : null}
        </div>
      </section>
      {d ? (
        <section className="v-sec is-tight">
          <h2 className="v-h3">What was done</h2>
          <Kv rows={d.timeline.map((t) => [t.step, `${t.state === "done" ? "" : `${t.state.replace(/_/g, " ")}: `}${t.text}`])} />
        </section>
      ) : null}
      <section className="v-sec is-tight">
        <p className="v-small v-faint">Light curves: NASA TESS, MAST. Star data: TESS Input Catalog and Gaia. Credit: ESA, Gaia DPAC. Nothing on this page announces a planet.</p>
        <p className="v-gap-s">
          <More href="/research/signals">All star signals</More>
        </p>
      </section>
    </>
  );
}
