// The whole discovery experience as one server component, so the explorer and the website tell the same story in the same order:
// the ledger first (what a visitor came for), then the four proofs, the three kinds of thing, the path, the bias, and the limits.
// The page around it (header, footer, breadcrumbs) belongs to each app.
import type { ReactNode } from "react";

import { BIAS } from "./content.ts";
import { DiscoveryCriteria } from "./DiscoveryCriteria.tsx";
import { DiscoveryPipeline } from "./DiscoveryPipeline.tsx";
import { SelectionBias } from "./SelectionBias.tsx";
import { Band, Hero, Kinds, LedgerSection, Never, type Counts } from "./Sections.tsx";
import type { VerifiedLedger } from "./verify.ts";

export interface DiscoveryPageProps {
  /** The verified ledger, or null when no signed ledger is attached. */
  ledger: VerifiedLedger | null;
  /** Counts the founder publishes, or null. */
  counts?: Counts | null;
  /** Where one entry's record lives: `<detailBase>/<number>`. */
  detailBase: string;
  /** The explorer's AI page, to link the model score from. */
  aiHref?: string;
  /** The signed ledger file, for download. */
  rawHref?: string;
  /** Another band, placed after the ledger (the website's signed showcase). */
  extra?: ReactNode;
}

export function DiscoveryPage({ ledger, counts, detailBase, aiHref, rawHref, extra }: DiscoveryPageProps) {
  return (
    <div className="dsc">
      <Hero
        ledger={ledger}
        title="Rare is not enough."
        lead="Mining finds rare simulated events, and every block trains a small model. Neither is a discovery. A discovery is the one kind of finding that survives four proofs and the founder's signature. This page shows what that takes, and lists what has passed."
      />
      <Band id="ledger" eyebrow="The ledger" title="Confirmed discoveries" lead="Only what the founder has signed is listed here. Nothing else on this chain is called a discovery.">
        <LedgerSection ledger={ledger} detailBase={detailBase} counts={counts} rawHref={rawHref} />
      </Band>
      {extra}
      <Band id="criteria" tone="sunk" eyebrow="The definition" title="Four proofs, then a signature" lead="A discovery is a rare outcome that meets all four criteria. Walk through them, and try marking them as met to see when a candidate becomes a discovery.">
        <DiscoveryCriteria />
      </Band>
      <Band id="kinds" eyebrow="Three words, three meanings" title="A score, a candidate, a discovery" lead="They sit close together on this chain, so each has its own name and none is ever called by another's.">
        <Kinds aiHref={aiHref} />
      </Band>
      <Band id="path" tone="sunk" eyebrow="The standard" title="From a winning block to a confirmed finding" lead="Every winning attempt is public. This is the path a claim built on one has to travel before anyone may call it a discovery, and why most never get to the end.">
        <DiscoveryPipeline />
      </Band>
      <Band id="bias" eyebrow="Why mining never proves" title={BIAS.title} lead={BIAS.lead}>
        <SelectionBias />
        <div className="dsc-fix dsc-reveal">
          <h3 className="dsc-h3">{BIAS.fixTitle}</h3>
          <ol className="dsc-fix__list">
            {BIAS.fix.map((f) => (
              <li key={f}>{f}</li>
            ))}
          </ol>
        </div>
      </Band>
      <Band id="limits" tone="sunk" eyebrow="Honest limits" title="What this page never does">
        <Never />
      </Band>
    </div>
  );
}
