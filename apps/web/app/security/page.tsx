// Security (§17.2): how to report a vulnerability, what is in scope, how the network is protected, what is not proven.
import type { Metadata } from "next";
import Link from "next/link";

import { Callout, Facts, Page, PageHero, Section } from "@/components/blocks";
import { reach } from "@/lib/contact";

export const metadata: Metadata = {
  title: "Security",
  description: "Report a security problem in Swanomaly privately, and read how the network protects itself and what is not proven yet.",
};
export const dynamic = "force-dynamic";

export default function Security() {
  const to = reach("security");
  return (
    <Page>
      <PageHero
        eyebrow="Security"
        title="Found a vulnerability? Tell us first."
        lead="A network that pays people to find rare events attracts people who look hard at it. We would rather hear from you than read about it."
        seed={27}
      />

      <Section id="report" eyebrow="Responsible disclosure" title="How to report">
        {to ? (
          <Callout tone="info" title="Report privately">
            <p>
              Send your report to <a href={`mailto:${to}`} className="underline">{to}</a>. Please do not open a public issue, post it in a chat channel or
              publish it before we have had a chance to fix it.
            </p>
          </Callout>
        ) : (
          <Callout tone="info" title="Report privately">
            <p>
              No dedicated reporting address is published yet. Send a private message to the project through a channel of the{" "}
              <Link href="/contact" className="underline">
                contact page
              </Link>
              , and do not describe the problem in a public place.
            </p>
          </Callout>
        )}
        <p>Please include:</p>
        <ul className="list-disc pl-24">
          <li>what you found and where (component, version, address of the page or the node);</li>
          <li>the steps to reproduce it, or a small proof of concept;</li>
          <li>what you think an attacker could do with it.</li>
        </ul>
        <p>
          We read every report. Please give us a reasonable time to fix a problem before you talk about it in public, and tell us if you plan to. We
          credit people who ask to be credited.
        </p>
      </Section>
      <Section id="scope" eyebrow="Scope" title="What we want to hear about">
        <Facts
          items={[
            ["In scope", "The consensus rules and the node, including the replay of attempts and shares; the miner and its packages; the reference pool; the wallets; the public API and the explorer; this website."],
            ["Especially wanted", "Forged, replayed or manipulated shares or blocks; a seed, nonce or trace digest that two nodes replay differently; ways to steer the table draw; loss or theft of funds; bypass of package verification; a pool template that pays a different address than the pool’s."],
            ["Out of scope", "Volumetric denial of service; social engineering of people; physical attacks; third-party services we do not run; reports from automated scanners without a demonstrated impact."],
          ]}
        />
        <p>
          Test only against your own accounts and a local development network. Do not access other people’s data, and do not degrade the network for others. See the{" "}
          <Link href="/legal/terms" className="underline">
            terms
          </Link>
          .
        </p>
      </Section>

      <Section id="rewards" title="Rewards">
        <p>
          No bug bounty is offered and no reward is promised for a report. Exploiting a bug instead of reporting it can cost you testnet program rewards under
          the{" "}
          <Link href="/legal/testnet" className="underline">
            testnet rules
          </Link>
          .
        </p>
      </Section>
      <Section id="design" eyebrow="Design" title="How the network protects itself">
        <ul className="list-disc pl-24">
          <li>A winning attempt is public. Every full node replays it, and every paid share, and accepts a block only if its own result matches the header. No committee, gateway or vault is trusted to say a block is valid.</li>
          <li>The miner address is part of the block template that the seed comes from, so a found attempt cannot be redirected to another address.</li>
          <li>The miner verifies every table package against a public release key before it mines with it. Releases, new versions of the desktop app included, are signed, and the <Link href="/download" className="underline">download page</Link> publishes the signing key.</li>
          <li>Wallets are non-custodial: keys never leave your device. Accounts can move to hybrid signatures that add a post-quantum signature.</li>
          <li>Consensus rules change only by an announced protocol upgrade, which each node operator chooses to install. It is meant to keep the history and the balances; nodes that do not install it can end up on a separate chain.</li>
          <li>An ordinary upgrade is announced at least 30 days ahead. A critical security flaw may be fixed on shorter notice under a strictly limited emergency procedure: the smallest fix only, never a change to the monetary rules or to balances, and a public report afterwards. The code does not enforce this procedure.</li>
          <li>Today the founder holds all the Table Council keys: the two-out-of-three rule is control by one person, not decentralised governance. Bringing in independent holders is an intention, not a feature.</li>
          <li>The code refuses the Council three things: deprecating the last table that can be drawn, adding a table or a version by transaction, and giving a draw weight to a training-only table. With two keys it can still change the weights and switch off every other table for good.</li>
        </ul>
      </Section>

      <Section id="not-proven" eyebrow="Honesty" title="What is not proven yet">
        <ul className="list-disc pl-24">
          <li>The replay rules are new and have not had an external review yet.</li>
          <li>Two engines that disagree on one seed would split the chain. Every table has golden test vectors. All seven launch tables pass them on one Linux machine and one Windows laptop (processor and NVIDIA engines); no other hardware or operating system has been checked.</li>
          <li>Replay costs every node time: one winning attempt and at most 128 paid shares per block. The cost is an estimate from the specification and is still to be measured.</li>
          <li>A pool operator holds the payouts of its miners. The chain does not protect you from a pool that does not pay.</li>
        </ul>
      </Section>
    </Page>
  );
}
