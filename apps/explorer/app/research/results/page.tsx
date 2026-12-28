import type { Metadata } from "next";

import { ResearchDown, ResearchPage } from "@/components/research";
import { ResultList } from "@/components/ResultList";
import { Points } from "@/components/ui";
import { results } from "@/lib/research";
import { plural } from "@/lib/view";

export const metadata: Metadata = { title: "Research results" };
export const dynamic = "force-dynamic";

export default async function Results() {
  const all = await results();
  return (
    <ResearchPage at="/research/results" title="Results, and failures." lede={`${all ? `${plural(all.found.length, "result")} and ${plural(all.failed.length, "failure")}, in the words of each study. ` : ""}No level means discovery.`}>
      {all ? (
        <>
          <section className="v-sec">
            <ResultList found={all.found} failed={all.failed} levels={Object.keys(all.levels)} />
          </section>
          <section className="v-sec is-tight" aria-labelledby="levels">
            <h2 className="v-h2" id="levels">
              What each level means
            </h2>
            <div className="v-gap-s">
              <Points items={Object.entries(all.levels).map(([k, v]) => [k.charAt(0).toUpperCase() + k.slice(1), v] as const)} />
            </div>
          </section>
        </>
      ) : (
        <ResearchDown what="The results" />
      )}
    </ResearchPage>
  );
}
