// Discoveries on the public site: what counts as a discovery, the ledger of confirmed ones (read from the founder's signed file), the
// path a claim has to travel and why mining proposes and never proves. The signed showcase of ADR 0107, one candidate the founder may
// choose to show, is a band of this page and appears only with its own signed-off file. Each record lives in the explorer.
import type { Metadata } from "next";

import { DiscoveryPage } from "@swanomaly/ui/discovery";
import "@swanomaly/ui/discovery.css";
import { loadLedgerFromEnv } from "@swanomaly/ui/discovery/verify";

import { DiscShowcase } from "@/components/disc-showcase";
import { loadScience } from "@/lib/science";
import { companion } from "@/lib/site";

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Discoveries",
  description: "What counts as a discovery on Swanomaly: four proofs and the founder's signature. The ledger of confirmed discoveries, and why mining proposes and never proves.",
};

export default function Science() {
  const ledger = loadLedgerFromEnv(process.env);
  const science = loadScience();
  const explorer = companion("explorer");
  return (
    <DiscoveryPage
      ledger={ledger}
      detailBase={`${explorer}/discoveries`}
      aiHref={`${explorer}/ai`}
      rawHref={ledger ? `${explorer}/discoveries/ledger.json` : undefined}
      extra={science?.showcase ? <DiscShowcase showcase={science.showcase} signOff={science.signOff} /> : null}
    />
  );
}
