// Network status: the live vital signs, the last blocks and the active tables, all from the public API (public chain
// data only, rule 2). When the API does not answer the page says so and invents nothing.
import type { Metadata } from "next";
import Link from "next/link";

import { utc } from "@swanomaly/ui";

import { NO_DATA } from "@swanomaly/ui/phase";

import { AiPulse } from "@/components/AiBits";
import { Callout, Page, PageHero, Section } from "@/components/blocks";
import { PulseFacts, readPulse } from "@/components/NetworkPulse";
import { api } from "@/lib/api";
import { inDraw, readBlocks, readTables, sceneBlocks } from "@/lib/chain";
import { GROUP_SHORT, groupOfTable } from "@/lib/scene";
import { companion } from "@/lib/site";


export const metadata: Metadata = { title: "Network status", description: "Live state of the Swanomaly network: height, addresses seen, latest blocks, active tables and the AI windows." };
export const dynamic = "force-dynamic";

export default async function StatusPage() {
  const [drawn, launch] = await Promise.all([readBlocks(), readTables()]);
  const [pulse, blocks, ai] = await Promise.all([readPulse(), api().blocks({ limit: 10 }).catch(() => null), api().ai().catch(() => null)]);
  const now = Math.floor(Date.now() / 1000);
  const tables = new Map((pulse.tables ?? []).map((t) => [t.table_id, t]));
  const active = inDraw(pulse.tables ?? []);
  return (
    <Page>
      <PageHero title="Network status" lead="Live from the public API each time the page loads. Unknown is written as unknown."
        scene={drawn?.length ? { kind: "chain", blocks: sceneBlocks(drawn, launch) } : { kind: "bell" }}
        sceneKey={`chain-${drawn?.[0]?.height ?? 0}`}
        hint={drawn?.length ? `The latest ${drawn.length} blocks of the mainnet. Point at one to read it.` : undefined}
      />

      <Section id="now" title="Right now">
        <PulseFacts pulse={pulse} now={now} />
      </Section>
      <Section id="blocks" title="Latest blocks">
        {blocks === null && pulse.waiting ? (
          <p className="text-14">{NO_DATA.body}</p>
        ) : blocks === null ? (
          <p className="text-14">The latest blocks cannot be read right now: the API does not answer.</p>
        ) : blocks.length === 0 ? (
          <p className="text-14">No block yet: the chain has none.</p>
        ) : (
          <div className="table-scroll" tabIndex={0} role="region" aria-label="Latest blocks, table">
            <table className="ledger text-14">
              <caption className="sr-only">The ten latest blocks</caption>
              <thead>
                <tr>
                  <th scope="col">Height</th>
                  <th scope="col">Table</th>
                  <th scope="col">Difficulty, bits</th>
                  <th scope="col">Time (UTC)</th>
                  <th scope="col">Shares</th>
                </tr>
              </thead>
              <tbody>
                {blocks.map((b) => {
                  const t = tables.get(b.table_id);
                  return (
                    <tr key={b.height}>
                      <th scope="row" className="font-normal">
                        <a href={`${companion("explorer")}/block/${b.height}`}>
                          {b.height.toLocaleString("en-US")}
                        </a>
                      </th>
                      <td className="whitespace-normal">{t ? `${t.code} · ${t.name}` : String(b.table_id)}</td>
                      <td>{Number(b.difficulty_bits).toFixed(1)}</td>
                      <td>{utc(b.timestamp)}</td>
                      <td>{b.share_count}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
        <p className="text-14">Each block carries its winning nonce and a digest of its run, so anyone can run it again.</p>
      </Section>
      <Section id="tables" title="Simulations in the draw">
        {pulse.tables === null ? (
          <p className="text-14">The registry does not answer right now.</p>
        ) : active.length === 0 ? (
          <p className="text-14">No table is active.</p>
        ) : (
          <ul className="cards" role="list">
            {active.map((t) => {
              const g = groupOfTable(t.table_id);
              return (
                <li key={t.table_id}>
                  <div className={`card fam-${g ?? "none"}`}>
                    <span className="t-eyebrow">{t.code}</span>
                    <span className="card-body">{t.name}</span>
                    {g ? <span className="fchip">{GROUP_SHORT[g]}</span> : null}
                  </div>
                </li>
              );
            })}
          </ul>
        )}
        <p className="text-14">
          More on the tables on the{" "}
          <Link href="/domains">
            domains page
          </Link>
          .
        </p>
      </Section>

      <Section id="ai" title="The windows of the models" lead="Each table's small model is graded every 720 blocks. A window that is still open gives a reading that can still change.">
        <AiPulse ai={ai} />
        <p className="text-14">
          What the models learn and how they are graded: <Link href="/ai">the AI trained block by block</Link>.
        </p>
      </Section>

      <Section id="quiet" title="A quiet chain is not always a broken one">
      <Callout tone="note">
        <p>
          The block time is a target, not a promise. If the figures above look stale for a long
          time, the explorer shows the chain itself, and the contact page says how to reach us.
        </p>
      </Callout>
      </Section>
    </Page>
  );
}
