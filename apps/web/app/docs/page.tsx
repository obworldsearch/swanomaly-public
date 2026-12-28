// Documentation hub (§17.2): where to start, the concepts, the reference, and a glossary of the words the project uses.
import type { Metadata } from "next";
import Link from "next/link";

import { Card, Cards, Page, PageHero, Section } from "@/components/blocks";
import { MINED, SOURCE_URL, companion } from "@/lib/site";

export const metadata: Metadata = { title: "Docs", description: "Guides, concepts, the public API and a glossary for Swanomaly." };

const GLOSSARY: ReadonlyArray<readonly [string, string]> = [
  ["Attempt", "One run of the drawn table’s simulator from a seed derived from the block template and a nonce, followed by the final hash condition. Also called a hash, in H/s."],
  ["Block", "A set of transactions found by one winning attempt. A block arrives about every 120 seconds."],
  ["Cygnet", "The smallest unit of SWNM. 1 SWNM is 100,000,000 cygnets."],
  ["Difficulty", "How hard a block is to win, in bits: k bits means that about 1 attempt in 2^k wins."],
  ["Draw", "The protocol’s random choice of one table for each block. It is part of consensus and cannot be steered."],
  ["Discovery", "A candidate that has four proofs (plausible, not found elsewhere, reproduced, confirmed by an outside expert) and that the founder has confirmed. Nothing less is a discovery."],
  ["Family", "One of the 29 domains of the catalogue, such as atmosphere, ocean, energy or space weather."],
  ["Hybrid address", "An address that needs two signatures to spend, one classical (Ed25519) and one post-quantum (ML-DSA-65). It starts with swnm1 on the mainnet."],
  ["Model step", "The small training step every block applies to the model of its table, in integer arithmetic, recomputed by every node."],
  ["Nonce", "The number that, with the block template, gives an attempt its seed. The nonce of the winning attempt is in the block header."],
  ["Pool", "An operator that hands out templates paying its own address and pays its miners itself. The chain has no notion of a pool."],
  ["Rarity", "How extreme a simulated event is, in bits: k bits means about 1 in 2^k runs. Before block 300 it also decided which runs could win; since then every valid run has the same chance."],
  ["Replay", "Running an attempt again to check it. Every node replays the winning attempt of a block and every paid share before it accepts the block."],
  ["Skill", "One minus a model's error over the error of a constant guess, on records the model never trained on. Above zero, the model beat the guess. It is a measurement, never a discovery."],
  ["Share", "An attempt that passes an easier test than a block, that every node replays and the protocol pays when the block of the same round lists it."],
  ["Table", `A simulation scenario with its simulator, engines and a rarity curve. The mainnet draws one of ${MINED} for every block.`],
  ["Trace digest", "The hash of a simulation’s trace. The block header carries it, and a node that replays the attempt must obtain the same value."],
  ["Window", "A run of 720 blocks. When it closes, the models' errors on it are published."],
  ["tSWNM", "The coin of the closed testnet. It had no value and was never traded; the testnet program counts it."],
];

export default function Docs() {
  const explorer = companion("explorer");
  return (
    <Page>
      <PageHero
        title="Everything you need, in one place"
        lead="Start by mining, understand the idea, or read the network from your own code."
      />

      <Section id="start" title="Get going">
        <Cards>
          <Card title="Mining guide" href="/mine" tag="Guide">
            <p>Windows and Linux, processor or graphics card, measured speeds, the command line and what you earn.</p>
          </Card>
          <Card title="Testnet program" href="/testnet" tag="Guide">
            <p>What the closed testnet counts, and what it pays.</p>
          </Card>
          <Card title="Wallet" href="/wallet" tag="Guide">
            <p>Web and desktop. Non-custodial, so look after your recovery phrase.</p>
          </Card>
          <Card title="Download and verify" href="/download" tag="Guide">
            <p>Files with checksums and signatures, and how to check them before you run anything.</p>
          </Card>
        </Cards>
      </Section>
      <Section id="concepts" title="Concepts">
        <Cards>
          <Card title="White paper" href="/whitepaper" tag="Concept">
            <p>The full design in one document: the idea, accounts, tokenomics, governance and the risks.</p>
          </Card>
          <Card title="The AI trained block by block" href="/ai" tag="Concept">
            <p>One small model per simulation, and one that is never mined, graded every 720 blocks on records they never saw.</p>
          </Card>
          <Card title="How it works" href="/how-it-works" tag="Concept">
            <p>The draw, the search, the reveal, the replay, the AI and the study, for complete beginners.</p>
          </Card>
          <Card title="Domains and tables" href="/domains" tag="Concept">
            <p>The {MINED} simulations in the draw, one per block, and the 29 domains of the catalogue.</p>
          </Card>
          <Card title="SWNM" href="/token" tag="Concept">
            <p>The cap, the halving schedule, where each block goes and what is burned.</p>
          </Card>
          <Card title="Roadmap" href="/roadmap" tag="Concept">
            <p>From the launch to science sponsored in SWNM, step by step to June 2027.</p>
          </Card>
          <Card title="FAQ" href="/faq" tag="Concept">
            <p>Short answers, including what is not proven yet.</p>
          </Card>
          <Card title="Security" href="/security" tag="Concept">
            <p>How the network protects itself and how to report a problem.</p>
          </Card>
        </Cards>
      </Section>
      <Section id="reference" title="Reference">
        <Cards cols={2}>
          <Card title="Public API" href="/api" tag="Reference">
            <p>REST, read-only GraphQL and a block stream, with every endpoint.</p>
          </Card>
          <Card title="Run your own node" href="/run-a-node" tag="Guide">
            <p>What it needs, which files to download, and how to start it.</p>
          </Card>
          <Card title="For exchanges and data sites" href="/exchanges" tag="Guide">
            <p>Network facts, deposits, withdrawals and supply figures.</p>
          </Card>
          <Card title="Run a pool" tag="Guide">
            <p>
              A pool hands out templates that pay its own address, and pays its miners itself. You do not need to ask us.{" "}
              <a href={`${SOURCE_URL}/blob/main/docs/POOL-OPERATORS.md`} className="underline" rel="noopener noreferrer">
                Pool operator guide
              </a>
              .
            </p>
          </Card>
          <Card title="Media kit" href="/brand" tag="Reference">
            <p>Logos, the coin icon, colours and short descriptions.</p>
          </Card>
          <Card title="Explorer" tag="Reference">
            <p>
              Blocks, transactions, addresses and tables, live.{" "}
              <a href={explorer} className="underline">
                Open the explorer
              </a>
              .
            </p>
          </Card>
        </Cards>
      </Section>
      <Section id="glossary" title="Glossary">
        <dl className="facts">
          {GLOSSARY.map(([term, def]) => (
            <div key={term} className="facts-row">
              <dt className="font-medium !text-text">{term}</dt>
              <dd className="!text-text-secondary">{def}</dd>
            </div>
          ))}
        </dl>
        <p className="text-14">
          Anything missing? Tell us on the{" "}
          <Link href="/contact" className="underline">
            contact page
          </Link>
          .
        </p>
      </Section>
    </Page>
  );
}
