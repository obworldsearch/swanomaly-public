// Supply (tokenomics, ADR 0106): the amounts the chain reports at its tip, in SWNM, nothing derived beyond one ratio. A
// figure the API does not answer is unknown, never 0.
import type { Metadata } from "next";

import { Amount, ErrorState, StatTile } from "@swanomaly/ui/components";
import type { Supply } from "@swanomaly/sdk";

import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { api } from "@/lib/api";
import { figure } from "@/lib/format";

export const metadata: Metadata = { title: "Supply" };
export const dynamic = "force-dynamic";

interface Line {
  label: string;
  value: number;
  group: "Supply" | "Locked" | "Pools";
}

function lines(s: Supply): Line[] {
  return [
    { group: "Supply", label: "Maximum supply", value: s.max_supply },
    { group: "Supply", label: "Mining ceiling", value: s.mining_ceiling },
    { group: "Supply", label: "Mined so far", value: s.mined_supply },
    { group: "Supply", label: "Created in total", value: s.created_supply },
    { group: "Supply", label: "Total supply", value: s.total_supply },
    { group: "Supply", label: "Circulating supply", value: s.circulating_supply },
    { group: "Supply", label: "Burned", value: s.burned },
    { group: "Locked", label: "Founder vesting (locked)", value: s.founder_vesting_locked },
    { group: "Locked", label: "Testnet vesting (locked)", value: s.testnet_vesting_locked },
    { group: "Locked", label: "Loyalty (locked)", value: s.loyalty_locked },
    { group: "Pools", label: "Sponsorship pool", value: s.sponsorship_pool },
    { group: "Pools", label: "Share pool", value: s.round_pool },
    { group: "Pools", label: "Operations balance", value: s.operations_balance },
  ];
}

const COLUMNS: Col<Line>[] = [
  { id: "label", header: "Figure", cell: (l) => l.label },
  { id: "value", header: "Amount", numeric: true, cell: (l) => <Amount value={l.value} /> },
];

export default async function SupplyPage() {
  const s = await api().supply().catch(() => null);
  const mined = s && s.mining_ceiling > 0 ? (s.mined_supply / s.mining_ceiling) * 100 : null;
  return (
    <div className="ex-main ex-stack">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Supply" }]} />
        <header className="ex-pagehead">
          <div>
            <h1 className="t-headline">Supply</h1>
            <p className="t-lead">The amounts the chain reports at its tip{s ? `, block ${figure(s.height)}` : ""}. Every figure is read from public chain data.</p>
          </div>
        </header>
      </div>
      {s === null ? (
        <ErrorState title="The supply figures did not load" headingLevel={2}>
          The explorer could not reach the public API. Nothing is shown rather than a guess. Reload the page to try again.
        </ErrorState>
      ) : (
        <>
          <section className="ex-figures ex-figures--page ex-figures--amounts" aria-label="Supply at a glance">
            <StatTile size="lg" label="Circulating supply" value={<Amount value={s.circulating_supply} size="lg" />} />
            <StatTile size="lg" label="Total supply" value={<Amount value={s.total_supply} size="lg" />} />
            <StatTile size="lg" label="Burned" value={<Amount value={s.burned} size="lg" />} />
            <StatTile size="lg" label="Mined so far" value={<Amount value={s.mined_supply} size="lg" />} />
          </section>
          {mined !== null ? (
            <section className="card" aria-labelledby="ceiling-h">
              <div className="card-head">
                <div>
                  <h2 id="ceiling-h" className="t-h2">
                    Mined against the mining ceiling
                  </h2>
                  <p className="card-note">
                    <Amount value={s.mined_supply} /> of a ceiling of <Amount value={s.mining_ceiling} />: {mined < 0.01 ? "under 0.01" : mined.toFixed(2)} %.
                  </p>
                </div>
              </div>
              <svg className="ex-meter" viewBox="0 0 100 4" preserveAspectRatio="none" role="img" aria-label={`Mined so far is ${mined.toFixed(4)} percent of the mining ceiling`}>
                <rect className="ex-meter__track" x="0" y="0" width="100" height="4" rx="2" />
                <rect className="ex-meter__fill" x="0" y="0" width={Math.max(0.8, Math.min(100, mined))} height="4" rx="2" />
              </svg>
            </section>
          ) : null}
          <section aria-labelledby="all-h" className="ex-stack-sm">
            <h2 id="all-h" className="t-h2">
              Every figure
            </h2>
            {(["Supply", "Locked", "Pools"] as const).map((g) => (
              <DataTable key={g} caption={g === "Supply" ? "Supply figures" : g === "Locked" ? "Locked amounts" : "Pools"} hideCaption={false} columns={COLUMNS} rows={lines(s).filter((l) => l.group === g)} getKey={(l) => l.label} density="compact" />
            ))}
          </section>
        </>
      )}
    </div>
  );
}
