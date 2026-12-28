// Testnet program page: the public testnet is closed. What happened, what the program counts and pays, and what is not proven yet. Every figure comes from the repository: the program's
// parameters (crates/swanomaly-primitives, ADR 0147), the frozen ledger and the link tool (an internal working paper).
// The deadline and the frozen ledger live in lib/site.ts.
import type { Metadata } from "next";
import Link from "next/link";

import { ButtonLink, Callout, Code, Page, PageHero, Section } from "@/components/blocks";
import { LINK_DEADLINE, TESTNET_FINAL } from "@/lib/site";

export const metadata: Metadata = {
  title: "Testnet program",
  description: "The Swanomaly public testnet is closed. How testnet work is counted and what the program pays on the mainnet.",
};
export const dynamic = "force-dynamic";

const n = (x: number) => x.toLocaleString("en-US");

export default function Testnet() {
  return (
    <Page>
      <PageHero
        title="The testnet is closed"
        lead="The public testnet was the first public network of Swanomaly. It ran an earlier design with its own twelve tables and coins that had no value. It is closed."
      >
        <ButtonLink href="#program">What is counted</ButtonLink>
        <ButtonLink href="/testnet/ledger" variant="secondary">
          Check your line
        </ButtonLink>
      </PageHero>

      <Section id="read-first" title="What this page is, and is not">
        <Callout tone="info" title="The mainnet is a new network">
          <p>
            Swanomaly is built as <strong>public replay</strong>: every node replays the winning attempt and every paid share, and no committee takes part. The
            mainnet started from a new genesis. Nothing was carried over from the testnet except what the testnet program counts, under the rules below.
          </p>
        </Callout>
        <Callout tone="risk" title="tSWNM had no value and was never traded.">
          <p>
            Testnet coins cannot be sold, bought or exchanged for SWNM. Anyone offering to buy or sell tSWNM is running a scam. The{" "}
            <a href="#program">testnet program</a> counts what each address earned and pays a fixed share in mainnet SWNM under published rules; it promises no
            value and no market.
          </p>
        </Callout>
      </Section>

      <Section id="closed" title="The testnet is closed and its ledger is frozen">
        <p>
          The final ledger of testnet work stops at <strong>block {n(TESTNET_FINAL.block)}</strong>: {TESTNET_FINAL.addresses} addresses. Nothing mined after
          that block counts. The ledger was built from the public testnet chain. The testnet servers are now stopped, and the block data is not published.
        </p>
        <p>
          The list first frozen read each share payout from the public API, which showed only a block&apos;s own part of the share pool. The chain also paid
          what earlier blocks had left in the pool, mostly from blocks that paid no share. The list was recomputed with that rule from the saved block data:
          614.15 tSWNM more in all, and no address has less than before. The recomputed list is the one the program pays from; the first one is kept and
          published beside it. <Link href="/testnet/ledger">Check your line</Link>. The Merkle root of the list is:
        </p>
        <Code label="Merkle root of the list" copyLabel="the Merkle root" wrap>
          {TESTNET_FINAL.merkleRoot}
        </Code>
        <p>The Merkle root of the list first frozen, as published when the testnet closed, stays the same:</p>
        <Code label="Merkle root of the list first frozen" copyLabel="the first Merkle root" wrap>
          {TESTNET_FINAL.firstMerkleRoot}
        </Code>
      </Section>

      <Section id="link" title="Linking is closed">
        <p>
          Links between a testnet address and a mainnet address were accepted until {LINK_DEADLINE}. The genesis of the mainnet holds the links that arrived before it was built: one posted now cannot
          be added, and an address that was not linked is not paid.
        </p>
        <ul>
          <li>If you linked with the same 24 words, open the mainnet wallet with those words: the payout is at the address it shows. The testnet and mainnet keys are different keys made from the same words.</li>
          <li>If you gave another mainnet address, the payout is at that address. Several testnet addresses may be linked to one mainnet address; their points were added.</li>
          <li>You can still check a claim file on your own computer with <code>swanomaly-link verify claim.json</code>.</li>
        </ul>
        <Callout tone="risk" title="Never post your 24 words">
          <p>Nobody from the team will ever ask for them. Anyone who knows your 24 words can take your coins.</p>
        </Callout>
      </Section>

      <Section id="program" title="Testnet program: what is counted and what is paid">
        <p>
          Swanomaly counts what each address earned on the public testnet and sets aside a share of the mainnet supply for the people who helped test it. It is not an
          offer to buy or sell anything, and it promises no value and no market.
        </p>
        <ul>
          <li>
            <strong>What counts.</strong> Every block reward and every share payout credited to your testnet address, up to block {n(TESTNET_FINAL.block)}. Fees do
            not count. The rewards ledger was built from testnet blockchain data. Mining rewards were recorded automatically. However, an address had to be linked to a
            mainnet address before the deadline to receive its allocation.
          </li>
          <li>
            <strong>What you can receive.</strong> 20 tSWNM earned = 1 SWNM, that is 5 % of what you earned, created in the mainnet genesis at the mainnet address you linked. 10 % of
            it is usable after 720 blocks (about one day) of the mainnet; the other 90 % unlocks linearly over the next 131,400 blocks (about six months). Example: 1,000
            tSWNM earned = 50 SWNM.
          </li>
          <li>
            <strong>Loyalty bonus.</strong> 25 % of your payout on top, minted once at the end of mainnet block 64,800 (9 periods of 7,200 blocks, about ten days each) for each
            participant whose linked address earned a mining reward in at least 6 of the 9 periods, and paid linearly over the next 64,800 blocks.
          </li>
          <li>
            <strong>A fixed ceiling.</strong> At most 160,000 SWNM are paid in conversions, and at most 200,000 SWNM (1 % of the supply) in all, with the loyalty bonus. If the
            testnet earned more than that, every payout is scaled down by the same factor. Nothing unclaimed is ever created.
          </li>
          <li>
            <strong>Exclusions.</strong> The founder, the team and the project&apos;s own funds are excluded.
          </li>
        </ul>
        <Callout tone="risk" title="Honest limits">
          <p>
            tSWNM itself had no value and cannot be sold or exchanged: the program pays in mainnet SWNM, once, under these rules. Splitting mining across many addresses
            gained little, and the final list was reviewed for it. The list is frozen and published with a Merkle root, so you can check your own line.
          </p>
        </Callout>
      </Section>

      <Section id="limits" title="What is not proven yet">
        <ul>
          <li>The replay rules are new and have not had an external review yet.</li>
          <li>
            Every node must obtain the same result as the miner for every seed, on every processor and operating system. All the launch tables pass their golden
            vectors on one Linux machine and one Windows laptop (processor and NVIDIA engines). No other hardware or operating system has been checked, and the replay cost
            per block is an estimate still to be measured.
          </li>
          <li>Where a table’s model was compared with real data, some tails are deeper than the historical record. Those tables are stress ranges for rare scenarios, not forecasts.</li>
          <li>The usefulness of the network is not demonstrated. It is an exploration of rare scenarios, and no discovery is claimed: a rare simulated scenario is not a scientific finding.</li>
        </ul>
      </Section>

      <Section id="who" title="Rules of the program">
        <ul>
          <li>Adults only. The <Link href="/legal/testnet">testnet rules</Link> still govern the program (counting, linking and abuse review), together with the <Link href="/legal/terms">terms of use</Link>.</li>
          <li>
            Report a mistake in the frozen list, or a bug, on the <Link href="/contact">contact page</Link>, and a security problem privately through the{" "}
            <Link href="/security">security page</Link>. Do not exploit it.
          </li>
          <li>
            Mining on the mainnet is permissionless: no account, no name, no email. See the <Link href="/mine">mining guide</Link>.
          </li>
        </ul>
      </Section>
    </Page>
  );
}
