// Discoveries: what a discovery is (four proofs and the founder's signature), the ledger of confirmed ones, and why mining proposes
// and never proves. The ledger comes from one file the founder signs; with none, the page says so and shows no count of its own.
import type { Metadata } from "next";

import { DiscoveryPage } from "@swanomaly/ui/discovery";
import "@swanomaly/ui/discovery.css";

import { ResearchTabs } from "@/components/research";
import { readCounts, readLedger } from "@/lib/disc";

export const metadata: Metadata = {
  title: "Discoveries",
  description: "What counts as a discovery on Swanomaly: four proofs and the founder's signature. The ledger of confirmed discoveries, and why mining proposes and never proves.",
};
export const dynamic = "force-dynamic";

export default async function Discoveries() {
  const ledger = readLedger();
  const counts = await readCounts();
  return (
    <div className="ex-main is-flush ex-disc">
      <ResearchTabs at="/discoveries" />
      <DiscoveryPage ledger={ledger} counts={counts} detailBase="/discoveries" aiHref="/ai" rawHref={ledger ? "/discoveries/ledger.json" : undefined} />
    </div>
  );
}
