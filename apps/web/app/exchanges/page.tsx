// For exchanges, custodians and sites that follow coins: the facts of the chain, how to connect, deposits, withdrawals and supply figures.
// The rules come from an internal working paper, walked through on a development network. No listing is announced here.
import type { Metadata } from "next";
import Link from "next/link";

import { ButtonLink, Callout, Code, Facts, Page, PageHero, Section, Steps } from "@/components/blocks";
import { readBlocks, readTables, sceneBlocks } from "@/lib/chain";
import { MAINNET, NETWORK, SOURCE_URL, companion, siteOrigin } from "@/lib/site";

export const metadata: Metadata = {
  title: "For exchanges",
  description: "What an exchange, a custodian or a data site needs to support SWNM: network facts, node, API, deposits, withdrawals, supply figures and logos.",
};
export const dynamic = "force-dynamic";

export default async function Exchanges() {
  const [blocks, tables] = await Promise.all([readBlocks(), readTables()]);
  const api = companion("api");
  return (
    <Page>
      <PageHero
        title="Everything you need to support SWNM"
        lead="For exchanges, custodians, wallets and data sites: the facts of the chain, how to connect, and how to handle deposits and withdrawals."
        scene={blocks?.length ? { kind: "chain", blocks: sceneBlocks(blocks, tables) } : { kind: "bell" }}
        sceneKey={`chain-${blocks?.[0]?.height ?? 0}`}
        hint={blocks?.length ? `The latest ${blocks.length} blocks of the mainnet. Point at one to read it.` : undefined}
      >
        <ButtonLink href="/contact">Contact the project</ButtonLink>
        <ButtonLink href="/brand" variant="secondary">
          Logos and texts
        </ButtonLink>
      </PageHero>
      <Section id="facts" title="The chain in brief">
        <Facts
          items={[
            ["Coin", "Swanomaly, ticker SWNM. A native coin, not a token on another chain."],
            ["Consensus", "Proof of work. Every full node runs the winning simulation of a block again before it accepts the block."],
            ["Mainnet", "Running since 27 December 2026"],
            ["Maximum supply", "20,000,000 SWNM. No coin sale and no founder premine."],
            ["Smallest unit", "1 SWNM is 100,000,000 cygnets (8 decimals)"],
            ["Block time", `${NETWORK.targetBlockSeconds} seconds, the target`],
            ["Accounts", "Balances with a nonce, like a bank account. Not a chain of unspent outputs."],
            ["Addresses", `Bech32m, starting with ${NETWORK.addressPrefix}. Chain id ${NETWORK.chainId}, coin type ${MAINNET.coinType.toLocaleString("en-US")}.`],
            ["Signatures", "Ed25519, or hybrid Ed25519 and ML-DSA-65 (post-quantum). Wallets make hybrid addresses."],
            ["Memo", "Up to 64 bytes, public"],
            ["Minimum fee", "10 cygnets per byte: 0.0005439 SWNM for a hybrid transfer, 0.0000178 for a classical one"],
            ["Confirmations", "30 recommended, about one hour"],
            ["Mined coins", `Can be spent after ${MAINNET.windowBlocks} blocks, about 24 hours`],
          ]}
        />
      </Section>
      <Section id="connect" title="Connect to the chain">
        <p>
          Run your own node for deposits and withdrawals. The node, the genesis file and the data files are on the <Link href="/download">download page</Link>, with checksums and signatures, and the{" "}
          <Link href="/run-a-node">node page</Link> shows how to start it. It answers JSON-RPC on your own machine. The indexer and the HTTP API on top of it are in the{" "}
          <a href={SOURCE_URL} rel="noopener noreferrer">
            source repository
          </a>
          .
        </p>
        <p>
          The <Link href="/api">public API</Link> is fine for tests and for reading: it needs no key and is limited per IP address.
        </p>
        <Code label="The tip of the chain" copyLabel="the status command">{`curl ${api}/v1/status`}</Code>
        <Code label="A block and its transactions" copyLabel="the block command">{`curl ${api}/v1/blocks/1000`}</Code>
        <Code label="An account" copyLabel="the account command">{`curl ${api}/v1/address/<${NETWORK.addressPrefix} address>`}</Code>
      </Section>
      <Section id="deposits" title="Deposits">
        <Steps
          items={[
            ["Give each customer an address", <p key="1">Derive one address per customer from a single recovery phrase. A shared address with a memo also works, but some customers will forget the memo.</p>],
            [
              "Follow the blocks",
              <p key="2">
                Read each new block and keep the transactions of kind <code>transfer</code> that pay one of your addresses. The block stream sends a <code>reorg</code> message when the chain steps back: return to
                that height and read again.
              </p>,
            ],
            ["Wait for 30 confirmations", <p key="3">Store the hash of the block with the deposit. Before you credit it, check that the block at that height still has the same hash.</p>],
            [
              "Count what can be spent",
              <p key="4">
                Use <code>spendable</code>, not <code>balance</code>: some accounts hold coins that are still maturing. Mining rewards are paid by the block itself, not by a transfer.
              </p>,
            ],
          ]}
        />
      </Section>
      <Section id="withdrawals" title="Withdrawals">
        <Steps
          items={[
            ["Check the address", <p key="1">Decode it as Bech32m, check the prefix {NETWORK.addressPrefix} and the length. Accept hybrid and classical addresses.</p>],
            ["Take the next nonce", <p key="2">Read the nonce of your account and number payments in order. A node holds up to 64 of them ahead of the current one.</p>],
            [
              "Sign, then broadcast",
              <p key="3">
                The wallet library of the source repository builds and signs a transfer without a network, so the key can stay on a machine that is offline. Send the result with <code>POST /v1/tx</code> or{" "}
                <code>send_transaction</code>, and keep the id.
              </p>,
            ],
            ["If a payment waits too long", <p key="4">Replace it: the same nonce, with a fee at least 10 % higher.</p>],
          ]}
        />
      </Section>
      <Section id="supply" title="Supply figures for data sites">
        <p>Three addresses answer one number each, in SWNM, as plain text. The full detail, with what is locked and burned, is in JSON.</p>
        <Code label="Circulating supply" copyLabel="the circulating supply address">{`${api}/v1/supply/circulating`}</Code>
        <Code label="Total supply" copyLabel="the total supply address">{`${api}/v1/supply/total`}</Code>
        <Code label="Maximum supply" copyLabel="the maximum supply address">{`${api}/v1/supply/max`}</Code>
        <Code label="Every figure, in cygnets" copyLabel="the supply detail address">{`${api}/v1/supply`}</Code>
        <p>
          Circulating means created, less burned, less what is still vesting and what the protocol holds in its pools. The <a href={`${companion("explorer")}/supply`}>explorer</a> shows each part, and{" "}
          <a href={`${companion("explorer")}/wallets`}>every address with its balance</a>.
        </p>
      </Section>
      <Section id="listing" title="Where a listing stands">
        <Callout tone="info" title="No exchange lists SWNM today">
          <p>
            A first listing is a priority of the <Link href="/roadmap">roadmap</Link>. When one is confirmed it will be announced on {siteOrigin().replace("https://", "")} and on the channels of the{" "}
            <Link href="/contact">contact page</Link>. Until then, anyone who offers SWNM on an exchange or asks for a payment to list it is not us. Nothing here is a promise of a price or of a market.
          </p>
        </Callout>
      </Section>
    </Page>
  );
}
