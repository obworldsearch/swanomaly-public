// Domains and tables (§17.2): the eight science families, the seven launch tables in play, then the 29 domains of the catalogue.
// The registry on the public API decides what is active; when it does not answer, the page falls back to the launch list
// and says so. A family is always named next to its colour.
import type { Metadata } from "next";
import Link from "next/link";
import { Suspense } from "react";

import { FAMILIES, GROUP_NAMES } from "@swanomaly/ui";

import { Callout, Page, PageHero, Section } from "@/components/blocks";
import { api } from "@/lib/api";
import { GROUP_ORDER, GROUP_SHORT, groupOfTable, type GroupKey } from "@/lib/scene";
import { DATA_CREDITS, LAUNCH_TABLES } from "@/lib/site";

export const metadata: Metadata = {
  title: "Domains and tables",
  description: "The seven simulation tables of the Swanomaly mainnet launch set, the eight science families and the 29 research domains of the catalogue.",
};
export const dynamic = "force-dynamic";

interface Row {
  table_id: number;
  code: string;
  name: string;
  family: string;
}

/** The title band is sent at once; what depends on the registry streams in after it, so the page paints without waiting for the API. */
export default function Domains() {
  return (
    <Page>
      <PageHero
        eyebrow="Domains and tables"
        title="Seven launch tables, 29 domains in the catalogue"
        lead="A table is one simulation scenario: a simulator, its engines and a rarity curve. Each block, the protocol draws one table, and every miner works on it."
        seed={11}
      />
      <Suspense fallback={<div className="domains-wait" role="status" aria-label="Reading the registry" />}>
        <Live />
      </Suspense>
    </Page>
  );
}

async function Live() {
  const tables = await api()
    .tables()
    .catch(() => null);
  const inPlay: Row[] = tables
    ? tables.filter((t) => t.status === "active").map((t) => ({ table_id: t.table_id, code: t.code, name: t.name, family: t.family }))
    : LAUNCH_TABLES.map((t) => ({ table_id: t.id, code: t.code, name: t.name, family: t.code.slice(0, 3) }));
  const activeIn = (code: string) => inPlay.filter((t) => t.family === code).length;
  const lit = FAMILIES.filter((f) => activeIn(f.code) > 0).length;
  const extra = (code: string) => LAUNCH_TABLES.find((t) => t.code === code);
  const byGroup = (g: GroupKey) => FAMILIES.filter((f) => f.group === g);
  return (
    <>
      <Section id="families" eyebrow="The map" title="Eight science families">
        <p className="fine">{`${lit} of the ${FAMILIES.length} domains have active tables ${tables ? "at the moment" : "at launch"}. The others would need a coordinated software upgrade, once each table is reviewed and signed.`}</p>
        {tables === null ? (
          <Callout tone="info">
            <p>The registry does not answer from here right now, so this is the launch list, not a live reading.</p>
          </Callout>
        ) : null}
        <ul className="family-map" role="list">
          {GROUP_ORDER.map((g) => {
            const domains = byGroup(g);
            const active = inPlay.filter((t) => groupOfTable(t.table_id) === g);
            return (
              <li key={g} className={`fmap fam fam-${g} reveal`}>
                <p className="fmap-name">
                  <span className="fmap-swatch" aria-hidden="true" />
                  <span>
                    <span className="sr-only">Family: </span>
                    {GROUP_SHORT[g]}
                  </span>
                </p>
                <h3 className="fmap-title">{GROUP_NAMES[g]}</h3>
                <p className="fmap-count">
                  <strong>{active.length > 0 ? `${active.length} active ${active.length === 1 ? "table" : "tables"}` : "Prepared"}</strong>
                  <span>{active.length > 0 ? active.map((t) => t.code).join(" · ") : "Not active yet"}</span>
                </p>
                <p className="fmap-domains">
                  {domains.map((d) => (
                    <Link key={d.code} href={`/domains/${d.code.toLowerCase()}`} title={d.name} aria-label={`${d.code}, ${d.name}`}>
                      {d.code}
                    </Link>
                  ))}
                </p>
              </li>
            );
          })}
        </ul>
      </Section>

      <Section id="tables" eyebrow="In play" title={`${inPlay.length} tables, one drawn for every block`}>
        <div className="table-scroll" tabIndex={0} role="region" aria-label="Tables in play">
          <table className="ledger">
            <caption className="sr-only">Simulation tables in play</caption>
            <thead>
              <tr>
                <th scope="col">Table</th>
                <th scope="col">Scenario</th>
                <th scope="col">Family</th>
                <th scope="col">Domain</th>
                <th scope="col">Engines</th>
              </tr>
            </thead>
            <tbody>
              {inPlay.map((t) => {
                const e = extra(t.code);
                const fam = FAMILIES.find((f) => f.code === t.family);
                const g = groupOfTable(t.table_id);
                return (
                  <tr key={t.table_id}>
                    <th scope="row">{t.code}</th>
                    <td className="wrap-cell">{t.name}</td>
                    <td>
                      <span className={`fchip fam fam-${g ?? "none"}`}>{g ? GROUP_SHORT[g] : "Unknown"}</span>
                    </td>
                    <td className="wrap-cell">{fam ? <Link href={`/domains/${fam.code.toLowerCase()}`}>{fam.name}</Link> : t.family}</td>
                    <td>{e?.cuda ? "CPU, NVIDIA GPU" : "CPU"}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        <p>
          No table helps anyone cause harm, and the catalogue keeps health, biology, chemistry and cyber subjects at population, system or aggregate level. Because winning attempts are
          public, each table’s output is reviewed once more with that in mind, and a table that fails the review is not part of launch.
        </p>
      </Section>

      <Section id="learning" eyebrow="The models" title="What each launch table’s model learns from">
        <p>
          Small open models learn modest, verified patterns on real public data, scored on held-out data, never a discovery. Each of the seven launch tables trains one small model on a file of real public
          records that is fixed when the network starts, and the model is scored on records it never trained on. It changes nothing about which blocks are valid or who is paid.
          An eighth training task, SPA-10, belongs to no mined table: it is never drawn, and every full node trains it with every block.
        </p>
        <ul>
          {LAUNCH_TABLES.map((t) => (
            <li key={t.code}>
              <strong>{t.code}</strong>, {t.name}: {t.learns}.
            </li>
          ))}
        </ul>
        <p>
          The two vetting tasks (SWX-04 and SPA-06) are not the physics of their tables, and neither finds a planet or claims one. The Kepler task is not a prospective test: it says what the archive
          decided for stars held out at random. The PHY-12 task is not a physics result.
        </p>
        <h3>Credits</h3>
        <ul>
          {DATA_CREDITS.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ul>
      </Section>

      <Section id="domains" eyebrow="The catalogue" title="29 domains">
        <div className="domain-groups">
          {GROUP_ORDER.map((g) => (
            <div key={g} className={`dgroup fam-${g}`}>
              <h3 className="dgroup-title">
                <span className="fchip">{GROUP_NAMES[g]}</span>
              </h3>
              <ul className="cards domain-cards" role="list">
                {byGroup(g).map((f) => {
                  const count = tables ? activeIn(f.code) : LAUNCH_TABLES.filter((t) => t.code.startsWith(f.code)).length;
                  return (
                    <li key={f.code} className="reveal">
                      <Link href={`/domains/${f.code.toLowerCase()}`} className="card dcard">
                        <span className="dcard-code">{f.code}</span>
                        <span className="dcard-name">{f.name}</span>
                        <span className="dcard-state">{count > 0 ? `${count} active ${count === 1 ? "table" : "tables"}` : "Not active yet"}</span>
                      </Link>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </div>
      </Section>
    </>
  );
}
