// One domain: its public table names (registry public fields only), with the launch list as the fallback.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { FAMILIES, GROUP_NAMES, familyOf } from "@swanomaly/ui";

import { Callout, Page, PageHero, Section } from "@/components/blocks";
import { api } from "@/lib/api";
import { GROUP_SHORT } from "@/lib/scene";
import { LAUNCH_TABLES } from "@/lib/site";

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
  const live = await api()
    .tables()
    .then((all) => all.filter((t) => t.family === f.code))
    .catch(() => null);
  const tables = live ?? LAUNCH_TABLES.filter((t) => t.code.startsWith(f.code)).map((t) => ({ table_id: t.id, version: 1, code: t.code, name: t.name, status: "active" }));
  const siblings = FAMILIES.filter((o) => o.group === f.group && o.code !== f.code);
  return (
    <Page>
      <PageHero eyebrow={`${f.code} · ${GROUP_NAMES[f.group]}`} title={f.name} lead="Part of the catalogue of 29 research domains." seed={f.ordinal + 20}>
        <span className={`fchip fam fam-${f.group}`}>
          <span className="sr-only">Family: </span>
          {GROUP_SHORT[f.group]}
        </span>
      </PageHero>
      <Section id="tables" eyebrow="Tables" title={tables.length > 0 ? `${tables.length} ${tables.length === 1 ? "table" : "tables"} of this domain` : "No table is active yet"}>
        {live === null ? (
          <Callout tone="info">
            <p>The registry does not answer from here right now: this is the launch list, not a live reading.</p>
          </Callout>
        ) : null}
        {tables.length === 0 ? (
          <p>No table of this domain is active. Adding one takes a coordinated software upgrade, once the table is reviewed and signed.</p>
        ) : (
          <ul className="cards cards-2" role="list">
            {tables.map((t) => (
              <li key={`${t.table_id}-${t.version}`} className="reveal">
                <div className={`card fam-${f.group}`}>
                  <span className="t-eyebrow">{t.code}</span>
                  <h3 className="card-title">{t.name}</h3>
                  <p className="card-body">{t.status === "active" ? "Active" : t.status}</p>
                </div>
              </li>
            ))}
          </ul>
        )}
        <p>
          <Link href="/domains">All domains and tables</Link>
        </p>
      </Section>
      {siblings.length > 0 ? (
        <Section id="related" eyebrow="Same family" title="Related domains">
          <ul className="cards" role="list">
            {siblings.map((s) => (
              <li key={s.code} className="reveal">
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
