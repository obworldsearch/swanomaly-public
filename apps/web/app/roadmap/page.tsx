// Roadmap (§17.2): the founder's four steps of 28 December 2026, from the launch to the first sponsored science. The months are targets: each
// item says what it is and, where it matters, what it depends on. No price, no exchange name and no listing date.
import type { Metadata } from "next";
import Link from "next/link";

import { simOf } from "@swanomaly/ui/stage/sims";

import { ButtonLink, Callout, Card, Cards, Page, PageHero, Section, Steps, Timeline, type Milestone } from "@/components/blocks";
import { readBlocks, readTables, sceneBlocks } from "@/lib/chain";
import { MINED, SOURCE_URL } from "@/lib/site";

export const metadata: Metadata = {
  title: "Roadmap",
  description: "From the mainnet launch to science sponsored in SWNM: what is done, and what the project works towards from January to June 2027.",
};
export const dynamic = "force-dynamic";

const PHASES = [
  {
    id: "foundation",
    when: "December 2026",
    title: "Foundation",
    status: "done",
    items: [
      { title: "Public testnet completed", status: "done", body: <>It closed at block 6,138. What its miners earned is counted by the <Link href="/testnet">testnet program</Link>.</> },
      { title: "Mainnet launched", status: "done", body: <>Running since 27 December 2026. At most 20,000,000 SWNM, created by mining. Since block 300, every valid run of a simulation has the same chance to win.</> },
      { title: "Source code published", status: "done", body: <>The node, the miner, the simulations and the applications are <a href={SOURCE_URL} rel="noopener noreferrer">open source</a>, under the Apache License 2.0.</> },
      { title: "Explorer, wallets and miner", status: "done", body: <>The explorer, the public API and the web wallet are online. The desktop app and the miner are on the <Link href="/download">download page</Link>, with checksums and signatures.</> },
    ],
  },
  {
    id: "ecosystem",
    when: "January to February 2027",
    title: "Ecosystem",
    status: "now",
    items: [
      { title: "Network optimization", status: "now", body: "Measure the cost of replaying every simulation, tune the limits that depend on it, and make nodes and miners faster." },
      { title: "New mining pools", status: "next", body: "More independent pools, with better documentation and support for the people who run them. Mining alone stays possible." },
      { title: "Improved tools", status: "next", body: "Miner, wallets, explorer and API: simpler to install and clearer to use. HiveOS and computers with several graphics cards get tested on real rigs." },
      { title: "Community growth", status: "next", body: <>Guides, support and regular news, on the channels of the <Link href="/contact">contact page</Link>.</> },
      { title: "A first exchange listing", status: "next", body: <>It is our priority for this step. It also depends on the exchanges, so we name none until it is signed. What an exchange needs is on the <Link href="/exchanges">page for exchanges</Link>.</> },
    ],
  },
  {
    id: "scientific-intelligence",
    when: "March to April 2027",
    title: "Scientific intelligence",
    status: "later",
    items: [
      { title: "Measurable on-chain AI results", status: "later", body: <>The models sit an exam every 720 blocks, on records they never saw. By then there should be enough exams to show what each one learned, good or bad. Read <Link href="/ai">how the AI works</Link>.</> },
      { title: "A wider Discovery Engine", status: "later", body: "More public data sets and more questions, each written down before anyone looks at the answer." },
      { title: "New research tables validated", status: "later", body: `${MINED[0]!.toUpperCase()}${MINED.slice(1)} simulations are in the draw today, out of a catalogue of 228. New ones are tested and reviewed first, then join through an announced upgrade.` },
    ],
  },
  {
    id: "sponsored-science",
    when: "May to June 2027",
    title: "Sponsored scientific computing",
    status: "later",
    items: [
      { title: "Research campaigns funded in SWNM", status: "later", body: "Our goal is to let companies and research institutions sponsor scientific simulations directly in SWNM." },
      { title: "First pilot campaigns", status: "later", body: "Our target is a first pilot within six months, subject to technical validation and to partners taking part." },
    ],
  },
] satisfies ReadonlyArray<{ id: string; when: string; title: string; status: "done" | "now" | "next" | "later"; items: Milestone[] }>;

const SUN = simOf(9001);

export default async function Roadmap() {
  const [blocks, tables] = await Promise.all([readBlocks(), readTables()]);
  return (
    <Page>
      <PageHero
        title="From a running chain to funded science"
        lead="The mainnet is live and its code is public. Next come the ecosystem, measured AI results, and research that organizations pay for in SWNM."
        scene={blocks?.length ? { kind: "chain", blocks: sceneBlocks(blocks, tables) } : { kind: "bell" }}
        sceneKey={`chain-${blocks?.[0]?.height ?? 0}`}
        hint={blocks?.length ? `The latest ${blocks.length} blocks of the mainnet. Point at one to read it.` : undefined}
      >
        <ButtonLink href="#sponsored">Sponsored science</ButtonLink>
        <ButtonLink href="/status" variant="secondary">
          The network today
        </ButtonLink>
      </PageHero>
      <Section id="phases" title="Four steps, to June 2027" wide>
        <Timeline phases={PHASES} />
        <Callout tone="info" title="Targets, not promises">
          <p>The months say when we aim to do the work. Order and scope change when measurements say so, and this page changes with them.</p>
        </Callout>
      </Section>
      <Section id="sponsored" title="Science that organizations fund" lead="Imagine an energy company funding research into solar storms, or an insurer sponsoring extreme-weather simulations." wide>
        <Steps
          items={[
            ["An organization funds a campaign", <p key="1">It chooses a simulation and a period, and pays in SWNM. The simulation is then drawn more often, within limits set by the protocol.</p>],
            ["Miners provide the computing power", <p key="2">Nothing changes for them: they run the simulation that the chain draws, on machines spread around the world.</p>],
            ["The sponsorship adds to their rewards", <p key="3">Half of the payment goes to the miners of the sponsored blocks, on top of the usual reward. The other half is burned.</p>],
            ["Anyone can check the result", <p key="4">Winning runs are public. Each can be run again, bit for bit, by the sponsor or by anybody else.</p>],
          ]}
        />
        <Cards cols={2}>
          <Card title="Solar storms" family="space">
            <p>{SUN.name} is in the draw today: the solar wind pushes on the Earth&apos;s magnetic field until something gives.</p>
          </Card>
          <Card title="Extreme weather" family="earth">
            <p>Tropical cyclones are in the draw too. More weather simulations are waiting in the catalogue.</p>
          </Card>
        </Cards>
        <Callout tone="note" title="Where it stands">
          <p>
            The sponsorship transaction is already in the protocol, and no campaign has run yet. The pilots will show what sponsors need: a campaign report, support, and simulations that match their questions. A
            result describes a model, not the real world. For organizations: <Link href="/enterprise">Enterprise</Link>.
          </p>
        </Callout>
        <p className="v-h3">A network secured by miners. Research funded by organizations. An ecosystem powered by SWNM.</p>
      </Section>
      <Section id="how" title="How the rules can change">
        <p>
          Changes to the rules are announced before they apply. A change to a consensus rule is a protocol upgrade: it is meant to keep the genesis, the history and the balances, applies from a stated
          block and runs only on the nodes whose operators install it. Nodes that do not can end up on a separate chain. An ordinary upgrade is announced at least 30 days ahead; a critical security
          flaw may use a shorter, strictly limited emergency procedure.
        </p>
        <p>
          The live network is on the <Link href="/status">status page</Link> and in the explorer.
        </p>
      </Section>
    </Page>
  );
}
