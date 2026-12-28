import type { Metadata } from "next";

import { ResearchPage } from "@/components/research";
import { Kv, Points } from "@/components/ui";
import { publicApiBase } from "@/lib/api";
import { discoveryUrl } from "@/lib/site";

export const metadata: Metadata = { title: "Method" };
export const dynamic = "force-dynamic";

export default function Method() {
  const r = discoveryUrl();
  const links: [string, string][] = [
    ["Chain API", `${publicApiBase().replace(/\/$/, "")}/v1/openapi.json`],
    ["Research API", `${r}/api/openapi.json`],
    ["Star search report", `${r}/api/pilot/report`],
    ["Full research report", `${r}/api/report.md`],
  ];
  return (
    <ResearchPage at="/research/method" title="How a study is run." lede="The rules are written before the data are read. What was not planned is marked as such.">
      <section className="v-sec">
        <h2 className="sr-only">The rules</h2>
        <Points
          across={3}
          items={[
            ["Protocol first", "Each study has a written protocol, with its pass lines, before any test data are opened."],
            ["Controls", "Shuffled labels, flipped signals and hidden artificial events show whether a method invents results."],
            ["Simple methods first", "An AI only counts if it beats the best simple method on data it has never seen."],
            ["Run again", "The seven modules have been run again from their inputs. This checks the figures, not the science."],
            ["Failures stay", "A failed test or a suspended result stays on the page, with its reason."],
            ["A person decides", "No result here has been reviewed by a person yet."],
          ]}
        />
      </section>
      <section className="v-sec is-tight">
        <h2 className="v-h3">Open interfaces, read only</h2>
        <Kv
          rows={links.map(([k, u]) => [
            k,
            <a key={u} className="v-link is-plain" href={u}>
              {u}
            </a>,
            true,
          ])}
        />
      </section>
    </ResearchPage>
  );
}
