// Roadmap (§17.2): what is built, what the testnet is doing now, and the exit criteria the mainnet waits for
// (an internal working paper). The mainnet targets about two weeks after the testnet opened, but starts only when the criteria hold.
import type { Metadata } from "next";
import Link from "next/link";

import { Callout, Page, PageHero, Section, Timeline, type Milestone } from "@/components/blocks";

export const metadata: Metadata = {
  title: "Roadmap",
  description: "From the public testnet to the mainnet: what is built, what is running, and the conditions the mainnet waits for.",
};

const PHASES = [
  {
    id: "built",
    when: "Built",
    title: "The specification, the tables and the apps",
    status: "done",
    items: [
      { title: "Public-replay specification", status: "done", body: "Block validity by replay, shares and the round pool, and the money split are specified and were approved by the founder on 11 December 2026. The consensus rules of the new network are not all implemented yet." },
      { title: "Twelve launch tables", status: "done", body: "Twelve simulation tables across ten domains, each with a processor engine, ten with a CUDA engine, golden vectors and signed packages (Linux today)." },
      { title: "Public apps", status: "done", body: "Explorer, public API, this website, the web wallet, the desktop app and the Android app, built for the earlier testnet and being adapted to the new network." },
    ],
  },
  {
    id: "testnet",
    when: "Now",
    title: "Public testnet",
    status: "now",
    items: [
      { title: "Core without a committee", status: "now", body: "Consensus, state, node and peer-to-peer rebuilt so that every node replays the winning attempt and every paid share, on a new genesis. Nothing is carried over from the earlier testnet." },
      { title: "Miners, pools and engines", status: "now", body: "The miner and its work service, a reference pool with an operator guide, Windows engines (.dll) and Windows and Linux packages checked against the same golden vectors, and the HiveOS package. Windows GPU engines are being finished." },
      { title: "Public testnet running", status: "now", body: <>Open to anyone, with coins that have no value. See the <Link href="/testnet" className="underline">testnet page</Link> and the live <Link href="/status" className="underline">network status</Link>.</> },
      { title: "Signed downloads", status: "next", body: <>Miners for Windows and Linux, the HiveOS archive, and the desktop and Android apps, with checksums and signatures on the <Link href="/download" className="underline">download page</Link> as signed releases are published.</> },
      { title: "Learn from the testnet", status: "now", body: "Find and fix bugs, measure real hardware, watch the difficulty settle, and test restarts and recoveries." },
    ],
  },
  {
    id: "before",
    when: "Before the mainnet",
    title: "What the mainnet waits for",
    status: "next",
    items: [
      { title: "Every table signed", status: "next", body: "A reviewed design document for each launch table, signed before the table is active on the mainnet." },
      { title: "Replay cost measured", status: "next", body: "The cost of replaying one attempt, measured on every table, and the limits it sets (for example the number of paid shares per block). The specification's estimate of about 10 ms on the slowest tables is not a measurement." },
      { title: "Fourteen days on target", status: "next", body: "Fourteen consecutive days meeting the published targets for block times, public API speed and availability." },
      { title: "Zero consensus faults", status: "next", body: "No invalid block accepted during the testnet, checked with weekly one-million-block simulations." },
      { title: "Bug bounty, ceremonies, recovery drills", status: "next", body: "A bug bounty live at launch, signed genesis and backup ceremonies, and a disaster-recovery drill passed." },
    ],
  },
  {
    id: "mainnet",
    when: "Target: about two weeks",
    title: "Mainnet",
    status: "later",
    items: [
      { title: "Launch when the conditions hold", status: "later", body: "We aim for about two weeks after the testnet opened, only if every condition above is met. The date and hour are announced in advance; we will not give a firm date before that." },
      { title: "Fixed supply, no pre-mine", status: "later", body: <>At most 20,000,000 SWNM can ever exist, created by mining. Details on the <Link href="/token" className="underline">SWNM page</Link>.</> },
    ],
  },
  {
    id: "after",
    when: "After",
    title: "Beyond launch",
    status: "later",
    items: [
      { title: "A model trained by mining", status: "now", body: "In the protocol since launch: a model for each trained table, in consensus. Next: its accuracy, published against a stated baseline from block 720 on, and an explorer page for it. A model score is never a discovery: the AI proposes, and only the founder confirms." },
      { title: "More tables", status: "later", body: "The catalogue holds 228 tables across 29 domains; more are switched on as each is reviewed and signed. Dual-use and harmful subjects stay excluded." },
      { title: "Enterprise studies", status: "later", body: <>Studies, exceedance curves and event sets for organisations that manage risk. See <Link href="/enterprise" className="underline">Enterprise</Link>.</> },
    ],
  },
] satisfies ReadonlyArray<{ id: string; when: string; title: string; status: "done" | "now" | "next" | "later"; items: Milestone[] }>;

export default function Roadmap() {
  return (
    <Page>
      <PageHero
        eyebrow="Roadmap"
        title="From the testnet to the mainnet"
        lead="What is built, what is running, and the conditions the mainnet waits for. We aim for about two weeks after the testnet opened, but the mainnet starts when the checks pass, not before."
        seed={15}
      />
      <Section id="phases" eyebrow="The plan" title="Phases, in order">
        <Callout tone="info" title="Targets, not promises">
          <p>Nothing here is a promise. Order and scope change when measurements say so. The state of each item is the state today.</p>
        </Callout>
        <Timeline phases={PHASES} />
      </Section>
      <Section id="how" eyebrow="Follow along" title="How to follow progress" narrow>
        <p>
          The live network is on the{" "}
          <Link href="/status" className="underline">
            status page
          </Link>{" "}
          and in the explorer. Changes to the rules are published before they apply: the consensus rules are fixed at genesis, and a change to one would
          mean a new network with a new genesis, announced in advance.
        </p>
      </Section>
    </Page>
  );
}
