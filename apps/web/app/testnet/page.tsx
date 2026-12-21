// Public testnet notice: what it is, how to take part, the entry points, what is not proven yet.
// Every claim comes from the repository: ADR 0135 (the twelve tables of the testnet), the protocol constants. The network facts
// (chain id, address prefix, entry points, package key) are read from lib/site.ts and nowhere else.
import type { Metadata } from "next";
import Link from "next/link";

import { BLOCKS_PER_DAY } from "@swanomaly/ui";

import { ButtonLink, Callout, Code, Facts, Page, PageHero, Section, Steps } from "@/components/blocks";
import { PulseFacts, readPulse } from "@/components/NetworkPulse";
import { NETWORK, TESTNET_TABLES, endpoints, minerCommand } from "@/lib/site";

export const metadata: Metadata = {
  title: "Public testnet",
  description: "Swanomaly's public testnet: free test coins with no value and twelve simulation tables. Mine it, break it, tell us what you find.",
};
export const dynamic = "force-dynamic";

const n = (x: number) => x.toLocaleString("en-US");

export default async function Testnet() {
  const pulse = await readPulse();
  const now = Math.floor(Date.now() / 1000);
  const e = endpoints();
  return (
    <Page>
      <PageHero
        eyebrow="Public testnet"
        title="Try the whole network before it matters"
        lead="The public testnet is a complete copy of Swanomaly: the same software and the same rules, with coins that have no value. Mine it, break it, tell us what you find."
        seed={3}
      >
        <ButtonLink href="/mine" arrow>
          Start mining
        </ButtonLink>
        <ButtonLink href="/status" variant="secondary">
          Live network status
        </ButtonLink>
      </PageHero>

      <Section id="read-first" eyebrow="Read this first" title="What this network is, and is not">
        <Callout tone="info" title="The rules on this page are those of the new network">
          <p>
            Swanomaly is being rebuilt as <strong>public replay</strong>: every node replays the winning attempt and every paid share, and no committee takes
            part. That design is specified and being built and tested. It starts from a new genesis, and nothing is carried over from the testnet that ran
            before it, which keeps running until the new network is ready.
          </p>
        </Callout>
        <Callout tone="risk" title="tSWNM has no value and is not traded anywhere.">
          <p>
            Testnet coins cannot be sold, bought or exchanged for SWNM. The testnet can be reset at any time, new versions will replace old ones, and
            downtime is normal. Taking part is not an investment. Anyone offering to buy or sell tSWNM is running a scam. A separate{" "}
            <a href="#program">testnet program</a> counts what each address earned and pays a fixed share in mainnet SWNM under published rules; it promises
            no value and no market.
          </p>
        </Callout>
      </Section>

      <Section id="live" eyebrow="Right now" title="The network as it is">
        <PulseFacts pulse={pulse} now={now} />
        <p>
          Read from the public API each time this page loads. More in the <a href={e.explorer}>explorer</a> and on the <Link href="/status">status page</Link>.
        </p>
      </Section>

      <Section id="start" eyebrow="Take part" title="Start in four steps">
        <Steps
          items={[
            [
              "Get the software",
              <p key="s1">
                The desktop app and the command-line miner are on the <Link href="/download">download page</Link> with their checksums and signatures, once a
                signed release is published there. Check a file before you open it.
              </p>,
            ],
            [
              "Create a wallet",
              <p key="s2">
                In the app, or in the <Link href="/wallet">web wallet</Link>. Your recovery phrase stays on your device. Testnet addresses start with{" "}
                <code>{NETWORK.addressPrefix}</code>.
              </p>,
            ],
            [
              "Measure your machine",
              <>
                <p>It prints how many attempts per second your processor makes on the reference table.</p>
                <Code label="Benchmark" copyLabel="the benchmark command">{"swanomaly-miner benchmark --table 1003"}</Code>
              </>,
            ],
            [
              "Mine",
              <>
                <p>
                  Start the app, or the miner with the entry points below and your payout address. It reports “share found” and “block found”. A winning
                  attempt is public: anyone can replay it. <Link href="/mine">Mining guide</Link>.
                </p>
                <Code label="Miner entry points" copyLabel="the miner command">{minerCommand()}</Code>
              </>,
            ],
          ]}
        />
      </Section>

      <Section id="how-it-pays" eyebrow="Rewards" title="How mining pays on the testnet">
        <ul>
          <li>The block winner, and the miners whose near-winning attempts (shares) are among the paid shares of the round, are paid by the protocol once every node has replayed them. No pool is needed, and pools are allowed.</li>
          <li>A reward can be spent after {n(BLOCKS_PER_DAY)} blocks, about 24 hours at the {NETWORK.targetBlockSeconds}-second target. Nothing else is locked.</li>
          <li>
            The subsidy schedule and the split of each block are on the <Link href="/token">SWNM page</Link>; on the testnet the coins are tSWNM.
          </li>
        </ul>
        <p>Testnet rewards are test coins. Nothing here is a promise that a mainnet will launch, when, or that SWNM will ever have a value or a market.</p>
      </Section>

      <Section id="program" eyebrow="Rewards" title="Testnet program: what is counted and what is paid">
        <p>
          Swanomaly counts what each address earns on the public testnet and sets aside a share of the mainnet supply for the people who help test it. It is
          not an offer to buy or sell anything, and it promises no value and no market.
        </p>
        <ul>
          <li>
            <strong>What counts.</strong> Every block reward and every share payout credited to your testnet address, from the first testnet block on. There is
            nothing to register to start: the list is rebuilt from the public chain, and anyone can recompute it with the tool and the method published with the
            list.
          </li>
          <li>
            <strong>What you can receive.</strong> 20 tSWNM earned = 1 SWNM, that is 5 % of what you earned, paid when the mainnet starts. 10 % of it can be spent
            after the first day of the mainnet; the other 90 % unlocks gradually over about six months. Example: 1,000 tSWNM earned = 50 SWNM.
          </li>
          <li>
            <strong>Loyalty bonus.</strong> 25 % of your payout on top, if you keep mining on the mainnet in at least 6 of its first 9 periods of about ten days.
          </li>
          <li>
            <strong>A fixed ceiling.</strong> At most 160,000 SWNM (0.8 % of the supply) are paid in conversions. If the testnet earned more than that, every
            payout is scaled down by the same factor. Nothing unclaimed is ever created.
          </li>
          <li>
            <strong>How to be included.</strong> Link your testnet address to the mainnet address you want to be paid on, by signing a message with your testnet
            key. Only linked addresses are on the list. The founder, the team and the project&apos;s own funds are excluded. The linking step is announced before it
            opens.
          </li>
        </ul>
        <Callout tone="risk" title="Honest limits">
          <p>
            tSWNM itself still has no value and cannot be sold or exchanged: the program pays in mainnet SWNM, once, under these rules. The mainnet is a target,
            not a promise, and if it does not launch nothing is paid. Splitting your mining across many addresses gains little, and the final list is reviewed
            for it; addresses that abuse the rules may be excluded. The list is frozen and published before the mainnet genesis, with a Merkle root, so you can
            check your own line.
          </p>
        </Callout>
      </Section>

      <Section id="network" eyebrow="Reference" title="Network details">
        <Facts
          items={[
            ["Network", `${NETWORK.name} · chain id ${NETWORK.chainId}`],
            ["Coin", `${NETWORK.coin} (no value)`],
            ["Address prefix", <code key="p">{NETWORK.addressPrefix}</code>],
            ["Target block time", `${NETWORK.targetBlockSeconds} seconds`],
            ["Tables in play", `${TESTNET_TABLES.length} (one is drawn for every block)`],
            ["Node (gRPC over TLS)", <code key="n">{e.node}</code>],
            ["Table packages", <code key="k">{e.packages}</code>],
            ["Public API", <code key="a">{e.api}</code>],
            ["Explorer", <code key="e">{e.explorer}</code>],
          ]}
        />
        <p>
          The release key is the public key the table packages are signed with: the miner refuses a package that does not match it. Other regional nodes
          are added as they come online.
        </p>
        <Code label="Release key (public)" copyLabel="the release key" wrap>
          {NETWORK.packageKey}
        </Code>
      </Section>

      <Section id="limits" eyebrow="Honesty" title="What is not proven yet">
        <ul>
          <li>The replay rules are new and have not had an external review yet.</li>
          <li>
            Every node must obtain the same result as the miner for every seed, on every processor and operating system. The golden-vector gate for
            Windows and Linux engines is still being built, and the replay cost per block is an estimate still to be measured.
          </li>
          <li>Where a table’s model was compared with real data, some tails are deeper than the historical record. Those tables are stress ranges for rare scenarios, not forecasts.</li>
          <li>The usefulness of the network is not demonstrated. It is an exploration of rare scenarios, and no discovery is claimed: a rare simulated scenario is not a scientific finding.</li>
        </ul>
      </Section>

      <Section id="who" eyebrow="Rules" title="Who may take part, and what we ask">
        <ul>
          <li>Adults only, on hardware they own or are allowed to use.</li>
          <li>
            Mining is permissionless: no account, no name, no email. The <Link href="/legal/testnet">testnet rules</Link>, the{" "}
            <Link href="/legal/terms">terms of use</Link> and the <Link href="/legal/miner-licence">miner licence</Link> apply.
          </li>
          <li>
            Report a bug on the <Link href="/contact">contact page</Link>, and a security problem privately through the <Link href="/security">security page</Link>. Do not
            exploit it.
          </li>
        </ul>
      </Section>
    </Page>
  );
}
