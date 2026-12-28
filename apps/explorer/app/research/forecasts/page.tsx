import type { Metadata } from "next";

import { PagedRows } from "@/components/Paged";
import { ResearchDown, ResearchPage } from "@/components/research";
import { Stat, Strip } from "@/components/ui";
import { forecasts } from "@/lib/research";
import { subjectName } from "@/lib/subjects";
import { count, share } from "@/lib/view";

export const metadata: Metadata = { title: "Dated forecasts" };
export const dynamic = "force-dynamic";

const at = (iso: string) => `${iso.slice(0, 16).replace("T", " ")} UTC`;

export default async function Forecasts() {
  const all = await forecasts();
  const scored = all?.filter((f) => /scored|hit|miss|resolved/i.test(f.state)).length ?? 0;
  const anchored = all?.filter((f) => f.anchored).length ?? 0;
  return (
    <ResearchPage at="/research/forecasts" title="Say it first. Check it after." lede="A forecast is dated and sealed before the event. Then it is scored in public, right or wrong.">
      {all ? (
        <section className="v-sec">
          <Strip label="Forecasts at a glance">
            <Stat value={count(all.length)} label="forecasts issued" />
            <Stat value={count(scored)} label="scored" />
            <Stat value={count(anchored)} label="written on the chain" />
          </Strip>
          {anchored === 0 ? <p className="v-say v-gap">None is written on the chain yet, so none counts as a proof.</p> : null}
          <div className="v-gap">
            <PagedRows
              caption="Dated forecasts"
              empty="No forecast issued yet."
              heads={[{ head: "Forecast", wrap: true }, { head: "Subject", wide: true }, { head: "Probability", num: true }, { head: "Issued", wide: true }, { head: "Window ends" }, { head: "State" }, { head: "Seal", wide: true }]}
              rows={all.map((f) => ({
                key: f.id,
                cells: [
                  f.title,
                  subjectName(f.domain),
                  f.probability === null ? "Not given" : share(f.probability),
                  at(f.issued),
                  at(f.ends),
                  f.state.replace(/_/g, " "),
                  <span key="s" className="v-mono v-faint" title={f.sha256}>
                    {f.sha256.slice(0, 12)}…
                  </span>,
                ],
              }))}
            />
          </div>
        </section>
      ) : (
        <ResearchDown what="The forecasts" />
      )}
    </ResearchPage>
  );
}
