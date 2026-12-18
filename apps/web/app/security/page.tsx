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
              The private reporting address is being published on this page. Until it appears, send a private message to the project on the{" "}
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
          Test only against your own accounts and the public testnet. Do not access other people’s data, and do not degrade the network for others. See the{" "}
          <Link href="/legal/terms" className="underline">
            terms
          </Link>
          .
        </p>
      </Section>

      <Section id="rewards" title="Rewards">
        <p>
          A bug bounty with published terms is part of the mainnet checklist (see the{" "}
          <Link href="/roadmap" className="underline">
            roadmap
          </Link>
          ). Until those terms are published, no reward is promised for a report. On the testnet, exploiting a bug instead of reporting it can cost you
          testnet rewards under the{" "}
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
          <li>The miner verifies every table package against a public release key before it mines with it. Releases and the desktop app’s updates are signed, and the <Link href="/download" className="underline">download page</Link> publishes the signing key.</li>
          <li>Wallets are non-custodial: keys never leave your device. Accounts can move to hybrid signatures that add a post-quantum signature.</li>
          <li>Consensus rules are fixed at genesis; a change would mean a new network, announced in advance.</li>
        </ul>
      </Section>

      <Section id="not-proven" eyebrow="Honesty" title="What is not proven yet">
        <ul className="list-disc pl-24">
          <li>The replay rules are new and have not had an external review yet.</li>
          <li>Two engines that disagree on one seed would split the chain. Every table has golden test vectors, and Windows and Linux builds of every engine must pass them before a package is signed; this gate is still being built.</li>
          <li>Replay costs every node time: one winning attempt and at most 128 paid shares per block. The cost is an estimate from the specification and is still to be measured.</li>
          <li>A pool operator holds the payouts of its miners. The chain does not protect you from a pool that does not pay.</li>
        </ul>
      </Section>
    </Page>
  );
}
