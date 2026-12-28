import type { Metadata } from "next";

import { ResearchDown, ResearchPage } from "@/components/research";
import { SourceTable } from "@/components/SourceTable";
import { sources } from "@/lib/research";
import { plural } from "@/lib/view";

export const metadata: Metadata = { title: "Data sources" };
export const dynamic = "force-dynamic";

export default async function Sources() {
  const all = await sources();
  return (
    <ResearchPage at="/research/sources" title="Where the data comes from." lede={`${all ? plural(all.length, "source") : "Sources"}, all public, each with its licence.`}>
      {all ? (
        <section className="v-sec">
          <SourceTable list={all} />
        </section>
      ) : (
        <ResearchDown what="The sources" />
      )}
    </ResearchPage>
  );
}
