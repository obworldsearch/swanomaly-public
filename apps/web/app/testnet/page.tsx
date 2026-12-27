// Testnet program page: the public testnet is closed. What happened, how to link a testnet address to a mainnet address before the
// deadline, what the program counts and pays, and what is not proven yet. Every figure comes from the repository: the program's
// parameters (crates/swanomaly-primitives, ADR 0147), the frozen ledger and the link tool (an internal working paper).
// The deadline and the frozen ledger live in lib/site.ts.
import type { Metadata } from "next";
import Link from "next/link";

import { ButtonLink, Callout, Code, Page, PageHero, Section, Steps } from "@/components/blocks";
import { contact } from "@/lib/contact";
import { LINK_DEADLINE, MAINNET_LIVE, TESTNET_FINAL, linkingOpen } from "@/lib/site";

export const metadata: Metadata = {
  title: "Testnet program",
  description: "The Swanomaly public testnet is closed. How testnet work is counted and how to link your address to the mainnet.",
};
export const dynamic = "force-dynamic";

const n = (x: number) => x.toLocaleString("en-US");

export default function Testnet() {
  const discord = contact().discord;
  const linking = linkingOpen();
  return (
    <Page>
      <PageHero
        eyebrow="Testnet program"
        title="The testnet is closed"
        lead="The public testnet was the first public network of Swanomaly. It ran an earlier design with its own twelve tables and coins that had no value. It is closed."
        seed={3}
      >
        <ButtonLink href={linking ? "#link" : "#program"} arrow>
          {linking ? "Link your address" : "What is counted"}
        </ButtonLink>
        <ButtonLink href="/status" variant="secondary">
          Network status
        </ButtonLink>
      </PageHero>

      <Section id="read-first" eyebrow="Read this first" title="What this page is, and is not">
        <Callout tone="info" title="The mainnet is a new network">
          <p>
            Swanomaly is built as <strong>public replay</strong>: every node replays the winning attempt and every paid share, and no committee takes part. The
            mainnet starts from a new genesis. Nothing is carried over from the testnet except what the testnet program counts, under the rules below.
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

      <Section id="closed" eyebrow="What happened" title="The testnet is closed and its ledger is frozen">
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

      <Section id="link" eyebrow="How to link" title="Link your testnet address to a mainnet address">
        {!linking ? (
          <Callout tone="note" title="The link window is closed">
            <p>
              {MAINNET_LIVE
                ? "The mainnet has started, and the genesis holds only the links that arrived before it was built. A link posted now cannot be added."
                : `The deadline was ${LINK_DEADLINE}. A claim posted now cannot be included in the genesis.`}
            </p>
          </Callout>
        ) : (
          <>
            <Callout tone="risk" title={`Deadline: ${LINK_DEADLINE}`}>
              <p>
                To be paid, link each testnet address to a mainnet address before the deadline. A claim that arrives later cannot be included in the genesis.
                An address that is not linked is never paid: its points are not created on the mainnet.
              </p>
            </Callout>
            <p>
              The signed <code>swanomaly-link</code> tool runs on your own computer. It needs no network and no running testnet. Get it, for Linux or Windows, from the
              pinned message of the link channel{" "}
              {discord ? (
                <>
                  of the project&apos;s{" "}
                  <a href={discord} rel="noopener noreferrer">
                    Discord
                  </a>
                </>
              ) : (
                "of the project's Discord"
              )}{" "}
              (<code>#link-your-address</code>), and check its signature before you run it.
            </p>
            <Steps
              items={[
                [
                  "Sign your claim",
                  <>
                    <p>
                      The tool asks for the 24 words of your testnet wallet, on your own computer. They are never sent anywhere. If you mined with a second account, add{" "}
                      <code>--index N</code>.
                    </p>
                    <Code label="Shell" copyLabel="the link command">{"swanomaly-link sign --same-words --out claim.json"}</Code>
                  </>,
                ],
                [
                  "Check the address",
                  <p key="s2">
                    The tool prints the testnet address of the claim. Check that it is the one you mined with: the start and the end of it are enough. If it is not,
                    you used the wrong account number.
                  </p>,
                ],
                [
                  "Post only claim.json",
                  <p key="s3">
                    Post the file <code>claim.json</code> in the link channel. It holds a public address and a signature, and nothing secret. You can check any claim
                    with <code>swanomaly-link verify claim.json</code>.
                  </p>,
                ],
              ]}
            />
            <ul>
              <li>
                <code>--same-words</code> pays the mainnet address of the same 24 words. The mainnet wallets open when the mainnet starts: open the mainnet wallet
                with the same words and the payout is there. The testnet and mainnet keys are different keys made from the same words. If you prefer another mainnet
                address, the tool takes <code>--mainnet-address &lt;address&gt;</code> instead.
              </li>
              <li>
                <strong>A wrong mainnet address loses the payout for good.</strong> Nothing in the genesis can recover it. If you link the same testnet address to two
                different mainnet addresses, you are asked which one is right and nothing is guessed. Several testnet addresses may link to the same mainnet address;
                their points are added.
              </li>
            </ul>
            <Callout tone="risk" title="Never post your 24 words">
              <p>Nobody from the team will ever ask for them. Anyone who knows your 24 words can take your coins, on the testnet and on the mainnet.</p>
            </Callout>
          </>
        )}
      </Section>

      <Section id="program" eyebrow="Rewards" title="Testnet program: what is counted and what is paid">
        <p>
          Swanomaly counts what each address earned on the public testnet and sets aside a share of the mainnet supply for the people who helped test it. It is not an
          offer to buy or sell anything, and it promises no value and no market.
        </p>
        <ul>
          <li>
            <strong>What counts.</strong> Every block reward and every share payout credited to your testnet address, up to block {n(TESTNET_FINAL.block)}. Fees do
            not count. The rewards ledger was built from testnet blockchain data. Mining rewards were recorded automatically. However, miners must link their
            testnet address to their mainnet address before the official deadline to receive their eligible allocation. (see <a href="#link">How to link</a>)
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
            tSWNM itself had no value and cannot be sold or exchanged: the program pays in mainnet SWNM, once, under these rules. The mainnet is a target, not a promise,
            and if it does not launch nothing is paid. Splitting your mining across many addresses gains little, and the final list is reviewed for it; addresses that abuse
            the rules may be excluded. The list is frozen and published before the mainnet genesis, with a Merkle root, so you can check your own line.
          </p>
        </Callout>
      </Section>

      <Section id="limits" eyebrow="Honesty" title="What is not proven yet">
        <ul>
          <li>The replay rules are new and have not had an external review yet.</li>
          <li>
            Every node must obtain the same result as the miner for every seed, on every processor and operating system. All seven launch tables pass their golden
            vectors on one Linux machine and one Windows laptop (processor and NVIDIA engines). No other hardware or operating system has been checked, and the replay cost
            per block is an estimate still to be measured.
          </li>
          <li>Where a table’s model was compared with real data, some tails are deeper than the historical record. Those tables are stress ranges for rare scenarios, not forecasts.</li>
          <li>The usefulness of the network is not demonstrated. It is an exploration of rare scenarios, and no discovery is claimed: a rare simulated scenario is not a scientific finding.</li>
        </ul>
      </Section>

      <Section id="who" eyebrow="Rules" title="Rules of the program">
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
