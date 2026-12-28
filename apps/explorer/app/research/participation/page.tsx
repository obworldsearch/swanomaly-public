import type { Metadata } from "next";

import { PagedRows } from "@/components/Paged";
import { ResearchDown, ResearchPage } from "@/components/research";
import { Stat, Strip } from "@/components/ui";
import { volunteers } from "@/lib/research";
import { count } from "@/lib/view";

export const metadata: Metadata = { title: "Participation" };
export const dynamic = "force-dynamic";

export default async function Participation() {
  const s = await volunteers();
  return (
    <ResearchPage at="/research/participation" title="Lend some computing time." lede="Miners can volunteer spare time for the research. It is off by default and unpaid: no reward depends on it.">
      {s ? (
        <section className="v-sec">
          <Strip label="Volunteer computing at a glance">
            <Stat value={count(s.tasks.issued)} label="tasks sent" />
            <Stat value={count(s.tasks.validated)} label="validated" />
            <Stat value={count(s.tasks.rejected)} label="rejected" />
            <Stat value={count(s.seen)} label={s.seen === 1 ? "volunteer seen" : "volunteers seen"} />
            <Stat value={count(s.active)} label="active in the last 10 min" />
          </Strip>
          <div className="v-gap">
            <PagedRows
              caption="Tasks by kind"
              empty="No task yet."
              heads={[{ head: "Task", wrap: true }, { head: "Returned", num: true }, { head: "Validated", num: true }, { head: "Rejected", num: true }]}
              rows={s.kinds.map((k) => ({ key: k.title, cells: [k.title, count(k.returned), count(k.validated), count(k.rejected)] }))}
            />
          </div>
          <p className="v-small v-faint v-gap-s">A validated task passed the coordinator&apos;s checks. It is not a scientific result.</p>
        </section>
      ) : (
        <ResearchDown what="The figures" />
      )}
    </ResearchPage>
  );
}
