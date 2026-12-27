// Legal index: every legal text of the project in one place.
import type { Metadata } from "next";

import { Card, Cards, Page, PageHero } from "@/components/blocks";
import { LEGAL_PAGES } from "@/lib/legal-content";

export const metadata: Metadata = { title: "Legal", description: "Terms, privacy, cookies, risks, safety policy, legal notice, testnet rules and licences." };

export default function LegalIndex() {
  return (
    <Page>
      <PageHero eyebrow="Legal" title="The small print, in plain words" lead="Every legal text of the project, in English. Read the risk disclosure before you mine or hold anything." />
      <div className="band section">
        <div className="wrap">
          <Cards>
            {LEGAL_PAGES.map((p) => (
              <Card key={p.slug} title={p.title} href={`/legal/${p.slug}`}>
                <p>{p.summary}</p>
              </Card>
            ))}
          </Cards>
        </div>
      </div>
    </Page>
  );
}
