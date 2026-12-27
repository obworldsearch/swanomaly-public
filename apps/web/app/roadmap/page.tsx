// Roadmap (§17.2): what is built, how the closed testnet is counted, and what the mainnet still needs. The mainnet has no date here:
// the founder announces the start on the official channels (an internal working paper).
import type { Metadata } from "next";
import Link from "next/link";

import { Callout, Page, PageHero, Section, Timeline, type Milestone } from "@/components/blocks";
import { LINK_DEADLINE, linkingOpen } from "@/lib/site";

export const metadata: Metadata = {
  title: "Roadmap",
  description: "From the closed public testnet to the mainnet: what is built and what comes next. There is no date.",
};

const phases = (linking: boolean) =>
  [
  {
    id: "built",
    when: "Built",
    title: "The specification, the tables and the apps",
    status: "done",
    items: [
      { title: "Public-replay specification", status: "done", body: "Block validity by replay, shares and the round pool, and the money split are specified and were approved by the founder." },
      { title: "Seven launch tables", status: "done", body: "The mainnet launch set is seven simulation tables across five domains (atmosphere, space weather, space, finance and particle physics), each with a processor engine, an NVIDIA GPU engine and golden vectors. Each table trains a small model on real public data. The packages of the mainnet are signed by the founder with the mainnet release key at launch; the public testnet ran its own set of twelve tables and is closed." },
      { title: "Public apps", status: "done", body: "Explorer, public API, this website, the web wallet and the desktop app: built for the mainnet release. The Android app is not available yet." },
      { title: "Core without a committee", status: "done", body: "Consensus, state, node and peer-to-peer rebuilt so that every node replays the winning attempt and every paid share, on a new genesis. Nothing is carried over from the earlier testnet." },
    ],
  },
  {
    id: "testnet",
    when: "Closed",
    title: "Public testnet",
    status: "done",
    items: [
      { title: "Public testnet closed", status: "done", body: <>The public testnet ran an earlier design and closed at block 6,138. Its work is counted by the testnet program: see the <Link href="/testnet" className="underline">testnet program page</Link>.</> },
      {
        title: "Link your testnet address",
        status: linking ? "now" : "done",
        body: !linking ? (
          `The link window closed on ${LINK_DEADLINE}. A link that arrived later cannot be in the genesis.`
        ) : (
          <>Testnet addresses can be linked to a mainnet address until {LINK_DEADLINE}. A link that arrives later cannot be in the genesis. See <Link href="/testnet#link" className="underline">how to link</Link>.</>
        ),
      },
      { title: "Miners, pools and engines", status: "done", body: "The miner and its work service, a reference pool, processor and NVIDIA engines for Windows and Linux. All seven launch tables pass their golden vectors on one Linux machine and one Windows laptop; no other hardware or operating system has been checked." },
      { title: "Signed downloads", status: "next", body: <>Miners and the desktop app for Windows and Linux, with checksums and signatures on the <Link href="/download" className="underline">download page</Link> as signed releases are published. macOS, Android and HiveOS builds are not available yet.</> },
    ],
  },
  {
    id: "before",
    when: "Before the mainnet",
    title: "What the mainnet waits for",
    status: "next",
    items: [
      { title: "First scores of the on-chain models", status: "next", body: <>Every block advances the model of its table, computed by every full node, and every {720} blocks the models are graded on held-out records. The first score appears when the first window closes, at block 1,439 of the mainnet, and it is read honestly. Read <Link href="/ai" className="underline">how it works</Link>.</> },
      { title: "A signed genesis", status: "next", body: "The genesis is built once and signed: the seven mined tables with equal weight, the eighth training task, the pinned data files, the hybrid-address rules, the stall relief and the address of the Development Fund. The genesis itself does not change afterwards; rules change only by an announced protocol upgrade that keeps the history and the balances." },
      { title: "Every table signed", status: "next", body: "A reviewed design document for each launch table, signed before the table is active on the mainnet." },
      { title: "Replay cost measured", status: "next", body: "The cost of replaying one attempt, measured on every table, and the limits it sets (for example the number of paid shares per block). The specification's estimate of about 10 ms on the slowest tables is not a measurement." },
      { title: "Ceremonies and recovery drills", status: "next", body: "Signed genesis and backup ceremonies, and a disaster-recovery drill passed." },
    ],
  },
  {
    id: "mainnet",
    when: "No date",
    title: "Mainnet",
    status: "later",
    items: [
      { title: "The start of the mainnet", status: "later", body: "There is no date here. The founder announces the start on the official channels. When the genesis is published, this site switches to the mainnet." },
      { title: "Fixed supply, no pre-mine", status: "later", body: <>At most 20,000,000 SWNM, created by mining: a rule the project commits not to change. Details on the <Link href="/token" className="underline">SWNM page</Link>.</> },
    ],
  },
  {
    id: "after",
    when: "After",
    title: "Beyond launch",
    status: "later",
    items: [
      { title: "A small model per table, in consensus", status: "now", body: "In the protocol: every full node computes the same training step for each table that has a model. On the mainnet launch set there are eight training tasks, on the seven mined tables and one that is never mined; each learns from a real public data file, and small open models learn modest, verified patterns, scored on held-out data, never a discovery. Next: the accuracy, published against a stated baseline from block 720 on, and an explorer page for it." },
      { title: "More tables", status: "later", body: "The catalogue holds 228 tables across 29 domains. No transaction adds one to a running network: each new table, once reviewed and signed, takes a coordinated software upgrade, which is not built. Dual-use and harmful subjects stay excluded." },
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
        lead="What is built, what the closed testnet leaves behind, and what the mainnet still needs. There is no date here."
        seed={15}
      />
      <Section id="phases" eyebrow="The plan" title="Phases, in order">
        <Callout tone="info" title="Targets, not promises">
          <p>Nothing here is a promise. Order and scope change when measurements say so. The state of each item is the state today.</p>
        </Callout>
        <Timeline phases={phases(linkingOpen())} />
      </Section>
      <Section id="how" eyebrow="Follow along" title="How to follow progress" narrow>
        <p>
          The live network is on the{" "}
          <Link href="/status" className="underline">
            status page
          </Link>{" "}
          and in the explorer. Changes to the rules are announced before they apply. A change to a consensus rule is a protocol upgrade: it is meant to keep the genesis, the history and the
          balances, applies from a stated block and runs only on the nodes whose operators install it. Nodes that do not can end up on a separate chain. An ordinary upgrade is announced at least
          30 days ahead; a critical security flaw may use a shorter, strictly limited emergency procedure.
        </p>
      </Section>
    </Page>
  );
}
