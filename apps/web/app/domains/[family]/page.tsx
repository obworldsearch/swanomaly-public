// One domain: its public table names (registry public fields only), with the launch list as the fallback.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { FAMILIES, GROUP_NAMES, familyOf } from "@swanomaly/ui";
import { simOf } from "@swanomaly/ui/stage/sims";

import { Callout, Page, PageHero, Section } from "@/components/blocks";
import { inDraw, readTables } from "@/lib/chain";
import { GROUP_SHORT } from "@/lib/scene";
import { LAUNCH_TABLES, companion } from "@/lib/site";

export const dynamic = "force-dynamic";
export const dynamicParams = false;

export function generateStaticParams() {
  return FAMILIES.map((f) => ({ family: f.code.toLowerCase() }));
}

export async function generateMetadata({ params }: { params: Promise<{ family: string }> }): Promise<Metadata> {
  const f = familyOf((await params).family);
  return { title: f ? f.name : "Domain" };
}

export default async function Family({ params }: { params: Promise<{ family: string }> }) {
  const f = familyOf((await params).family);
  if (!f) notFound();
  const live = (await readTables())?.filter((t) => t.family === f.code) ?? null;
  const drawn = new Set(live ? inDraw(live).map((t) => t.table_id) : LAUNCH_TABLES.filter((t) => !t.retired).map((t) => t.id));
  const tables = live ?? LAUNCH_TABLES.filter((t) => t.code.startsWith(f.code)).map((t) => ({ table_id: t.id, version: 1, code: t.code, name: t.name, status: t.retired ? "deprecated" : "active" }));
  const shown = tables.map((t) => simOf(t.table_id)).find((s) => s.kind !== null);
  const state = (t: { table_id: number; status: string }) => (drawn.has(t.table_id) ? "In the draw" : t.status === "active" ? "Training only, never mined" : "No longer mined");
  const siblings = FAMILIES.filter((o) => o.group === f.group && o.code !== f.code);
  return (
    <Page>
      <PageHero over={`${f.code}, ${GROUP_NAMES[f.group]}`} title={f.name} lead="Part of the catalogue of 29 research domains." scene={shown && shown.kind !== null ? { kind: "sim", sim: shown.kind, group: shown.group } : undefined}>
        <span className={`fchip fam fam-${f.group}`}>
          <span className="sr-only">Family: </span>
          {GROUP_SHORT[f.group]}
        </span>
      </PageHero>
      <Section id="tables" title={tables.length > 0 ? tables.length === 1 ? "Its simulation" : "Its simulations" : "No simulation yet"}>
        {live === null ? (
          <Callout tone="info">
            <p>The registry does not answer from here right now: this is the list kept by the site, not a live reading.</p>
          </Callout>
        ) : null}
        {tables.length === 0 ? (
          <p>No table of this domain is in the draw. Adding one takes a coordinated software upgrade, once the table is reviewed and signed.</p>
        ) : (
          <ul className="cards cards-2" role="list">
            {tables.map((t) => (
              <li key={`${t.table_id}-${t.version}`}>
                <div className={`card fam-${f.group}`}>
                  <span className="t-eyebrow">{t.code}</span>
                  <h3 className="card-title">{t.name}</h3>
                  <p className="card-body">{state(t)}</p>
                </div>
              </li>
            ))}
          </ul>
        )}
        <p>
          <Link href="/domains">All simulations and domains</Link>
          {tables.length ? (
            <>
              {", "}
              <a href={`${companion("explorer")}/tables`}>their blocks in the explorer</a>
            </>
          ) : null}
        </p>
      </Section>
      {siblings.length > 0 ? (
        <Section id="related" title="Related domains">
          <ul className="cards" role="list">
            {siblings.map((s) => (
              <li key={s.code}>
                <Link href={`/domains/${s.code.toLowerCase()}`} className={`card dcard fam-${s.group}`}>
                  <span className="dcard-code">{s.code}</span>
                  <span className="dcard-name">{s.name}</span>
                </Link>
              </li>
            ))}
          </ul>
        </Section>
      ) : null}
    </Page>
  );
}
