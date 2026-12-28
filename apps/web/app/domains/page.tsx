// Simulations and domains (§17.2): the simulations in the draw, what their models learn from, the eight science families and the 29 domains.
// The registry on the public API decides what is active; when it does not answer, the page falls back to the launch list
// and says so. A family is always named next to its colour.
import type { Metadata } from "next";
import Link from "next/link";
import { Suspense } from "react";

import { FAMILIES, GROUP_NAMES } from "@swanomaly/ui";
import { SimTile } from "@swanomaly/ui/stage";
import { simOf } from "@swanomaly/ui/stage/sims";

import { Callout, Page, PageHero, Section } from "@/components/blocks";
import { inDraw, readTables } from "@/lib/chain";
import { GROUP_ORDER, GROUP_SHORT, groupOfTable, type GroupKey } from "@/lib/scene";
import { DATA_CREDITS, MINED_TABLES, TRAINING_ONLY_TASKS, companion, inWords } from "@/lib/site";

export const metadata: Metadata = {
  title: "Simulations and domains",
  description: "The simulations a Swanomaly block can be drawn from, what their models learn from, the eight science families and the 29 research domains of the catalogue.",
};
export const dynamic = "force-dynamic";

const TOUR = MINED_TABLES.flatMap((t) => {
  const s = simOf(t.id);
  return s.kind === null ? [] : [{ sim: s.kind, group: s.group, name: s.name }];
});
const cap = (w: string) => w[0]!.toUpperCase() + w.slice(1);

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
        title="The simulations, and the 29 domains behind them"
        lead="A table is one simulation scenario, with its simulator and its engines. For each block the protocol draws one, and every miner works on it."
        scene={{ kind: "tour", sims: TOUR }}
      />
      <Suspense fallback={<div className="domains-wait" role="status" aria-label="Reading the registry" />}>
        <Live />
      </Suspense>
    </Page>
  );
}

async function Live() {
  const tables = await readTables();
  const inPlay: Row[] = tables
    ? inDraw(tables).map((t) => ({ table_id: t.table_id, code: t.code, name: t.name, family: t.family }))
    : MINED_TABLES.map((t) => ({ table_id: t.id, code: t.code, name: t.name, family: t.code.slice(0, 3) }));
  const activeIn = (code: string) => inPlay.filter((t) => t.family === code).length;
  const lit = FAMILIES.filter((f) => activeIn(f.code) > 0).length;
  const extra = (code: string) => MINED_TABLES.find((t) => t.code === code);
  const byGroup = (g: GroupKey) => FAMILIES.filter((f) => f.group === g);
  return (
    <>
      <section className="v-sec is-clear" data-theme="ink" aria-labelledby="tables">
        <div className="v-hd">
          <div>
            <h2 className="v-h2" id="tables">
              {cap(inWords(inPlay.length))} simulations, one drawn for every block
            </h2>
            <p className="v-lede">Each has the same base weight. A sponsor can add at most 5 % of the draw to one table, and 40 % in total.</p>
          </div>
          <a className="v-link" href={`${companion("explorer")}/tables`}>
            Live registry <span aria-hidden="true">→</span>
          </a>
        </div>
        {tables === null ? <p className="v-dim">The registry does not answer from here right now, so this is the list kept by the site, not a live reading.</p> : null}
        <div className="v-tiles">
          {inPlay.map((t) => {
            const s = simOf(t.table_id, t);
            return (
              <a key={t.table_id} className="v-tile" href={`${companion("explorer")}/tables/${t.code}`}>
                {s.kind === null ? null : <SimTile sim={s.kind} group={s.group} />}
                <div className="v-tile__foot">
                  <div>
                    <h3 className="v-h3">{s.name}</h3>
                    <p className="v-small v-faint">{t.code}</p>
                  </div>
                </div>
              </a>
            );
          })}
        </div>
        <p className="v-small v-faint v-gap-s">Animated illustrations.</p>
      </section>

      <Section id="learning" title="What each one simulates, and what its model learns" wide>
        <ul className="sims" role="list">
          {inPlay.map((t) => {
            const e = extra(t.code);
            const fam = FAMILIES.find((f) => f.code === t.family);
            const g = groupOfTable(t.table_id);
            return (
              <li key={t.table_id}>
                <div>
                  <h3 className="v-h3">{e?.name ?? t.name}</h3>
                  <p>
                    <span className={`fchip fam fam-${g ?? "none"}`}>{t.code}</span>
                  </p>
                  <p className="v-small">{fam ? <Link href={`/domains/${fam.code.toLowerCase()}`}>{fam.name}</Link> : t.family}</p>
                </div>
                <p>{e?.simulates ?? "A simulation of the registry."}</p>
                <div>
                  <p>{e ? `Its model learns ${e.learns}.` : null}</p>
                  <p className="v-small v-faint">{e?.credit}</p>
                </div>
              </li>
            );
          })}
          {TRAINING_ONLY_TASKS.map((t) => (
            <li key={t.code}>
              <div>
                <h3 className="v-h3">{t.name}</h3>
                <p>
                  <span className="fchip">{t.code}</span>
                </p>
              </div>
              <p>Never mined: no block is drawn on it. Every full node trains its model with every block.</p>
              <div>
                <p>Its model learns {t.learns}.</p>
                <p className="v-small v-faint">{t.credit}</p>
              </div>
            </li>
          ))}
        </ul>
        <p>
          Small open models learn modest patterns on real public data, scored on records they never trained on, never a discovery. It changes nothing about which blocks are valid or who is paid. The two
          vetting tasks (SWX-04 and SPA-06) are not the physics of their tables, and neither finds a planet or claims one. The Kepler task is not a prospective test: it says what the archive decided for
          stars held out at random. The PHY-12 task is not a physics result.
        </p>
        <p>
          No table helps anyone cause harm, and the catalogue keeps health, biology, chemistry and cyber subjects at population, system or aggregate level. Because winning attempts are public, each
          table’s output is reviewed once more with that in mind, and a table that fails the review is not added.
        </p>
        <details className="v-fold">
          <summary>Data credits</summary>
          <div className="v-fold__body">
            {DATA_CREDITS.map((c) => (
              <p key={c}>{c}</p>
            ))}
          </div>
        </details>
      </Section>

      <Section id="families" title="Eight science families" wide>
        <p className="fine">{`${lit} of the ${FAMILIES.length} domains have a simulation in the draw. The others would need a coordinated software upgrade, once each table is reviewed and signed.`}</p>
        {tables === null ? (
          <Callout tone="info">
            <p>The registry does not answer from here right now, so this is the list kept by the site, not a live reading.</p>
          </Callout>
        ) : null}
        <ul className="family-map" role="list">
          {GROUP_ORDER.map((g) => {
            const domains = byGroup(g);
            const active = inPlay.filter((t) => groupOfTable(t.table_id) === g);
            return (
              <li key={g} className={`fmap fam fam-${g}`}>
                <h3 className="fmap-title">{GROUP_NAMES[g]}</h3>
                <p className="fmap-count">
                  <strong>{active.length > 0 ? `${active.length} in the draw` : "Prepared"}</strong>
                  <span>{active.length > 0 ? active.map((t) => t.code).join(" · ") : "No simulation yet"}</span>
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

      <Section id="domains" title="29 domains" wide>
        <div className="domain-groups">
          {GROUP_ORDER.map((g) => (
            <div key={g} className={`dgroup fam-${g}`}>
              <h3 className="dgroup-title">
                <span className="fchip">{GROUP_NAMES[g]}</span>
              </h3>
              <ul className="cards domain-cards" role="list">
                {byGroup(g).map((f) => {
                  const count = tables ? activeIn(f.code) : MINED_TABLES.filter((t) => t.code.startsWith(f.code)).length;
                  return (
                    <li key={f.code}>
                      <Link href={`/domains/${f.code.toLowerCase()}`} className="card dcard">
                        <span className="dcard-code">{f.code}</span>
                        <span className="dcard-name">{f.name}</span>
                        <span className="dcard-state">{count > 0 ? `${count} in the draw` : "Not active yet"}</span>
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
