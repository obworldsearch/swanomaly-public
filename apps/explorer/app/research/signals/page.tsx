import type { Metadata } from "next";
import { Suspense } from "react";

import { ResearchDown, ResearchPage } from "@/components/research";
import { SignalTable } from "@/components/SignalTable";
import { RowsSkeleton } from "@/components/Skeletons";
import { OUTCOMES, type PilotStats, pilotStats, signalRows } from "@/lib/research";
import { count } from "@/lib/view";

export const metadata: Metadata = { title: "Star signals" };
export const dynamic = "force-dynamic";

export default async function Signals() {
  const stats = await pilotStats();
  return (
    <ResearchPage
      at="/research/signals"
      title="Every dip in the light."
      lede={`${stats ? `${count(stats.signals)} signals found in the light of ${count(stats.stars)} stars` : "Signals found in the light of stars"} seen by NASA's TESS telescope, with what became of each one.`}
    >
      <section className="v-sec">
        <Suspense fallback={<RowsSkeleton rows={12} cols={7} label="Loading the signals" />}>
          <Rows stats={stats} />
        </Suspense>
      </section>
    </ResearchPage>
  );
}

// The whole list takes a few seconds to read the first time: the page does not wait for it.
async function Rows({ stats }: { stats: PilotStats | null }) {
  const rows = stats ? await signalRows() : null;
  if (!stats || !rows) return <ResearchDown what="The list of signals" />;
  return (
    <>
      <SignalTable first={rows.slice(0, 25)} outcomes={OUTCOMES.map((key) => ({ key, name: stats.names[key] ?? key, n: stats.categories[key] ?? 0 }))} />
      <p className="v-small v-faint v-gap-s">Light curves: NASA TESS, from the Mikulski Archive for Space Telescopes. Star data: TESS Input Catalog and Gaia. Credit: ESA, Gaia DPAC.</p>
    </>
  );
}
