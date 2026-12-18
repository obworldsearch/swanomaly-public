// Wallet (§17.2): the three ways to hold SWNM, what "non-custodial" means here, and what to do with the recovery phrase.
import type { Metadata } from "next";
import Link from "next/link";

import { ButtonLink, Callout, Card, Cards, Facts, Page, PageHero, Section } from "@/components/blocks";
import { NETWORK, companion } from "@/lib/site";

export const metadata: Metadata = {
  title: "Wallet",
  description: "Swanomaly wallets are non-custodial: your keys are created and kept on your device. Web, desktop and Android.",
};

export default function Wallet() {
  return (
    <Page>
      <PageHero
        eyebrow="Wallet"
        title="Your keys stay with you"
        lead="Swanomaly wallets are non-custodial. The keys are created on your device, kept on your device, and never sent to us. We cannot see them, and we cannot recover them."
        seed={31}>
        <ButtonLink href={companion("wallet")} external>
          Open the web wallet
        </ButtonLink>
        <ButtonLink href="/download" variant="secondary">
          Desktop and Android
        </ButtonLink>
      </PageHero>

      <Section id="ways" eyebrow="Choose" title="Three ways to hold your coins">
        <Cards>
          <Card title="Web wallet" tag="Any browser">
            <p>
              Runs in your browser. The wallet is stored in your browser’s own storage, encrypted with your password, and never leaves your device. The
              right choice on iPhone, where no app is offered yet.
            </p>
          </Card>
          <Card title="Desktop app" tag="Windows, macOS, Linux">
            <p>Wallet and miner in one app. It installs updates only when their signature matches our published key.</p>
          </Card>
          <Card title="Android app" tag="Phone">
            <p>Pair your phone with your mining computer to watch it, and get a notification when a watched address is paid (optional).</p>
          </Card>
        </Cards>
        <p className="text-14">
          Files for the desktop and Android apps, with their checksums and signatures, are on the{" "}
          <Link href="/download" className="underline">
            download page
          </Link>{" "}
          as soon as a signed release is published there.
        </p>
      </Section>
      <Section id="phrase" eyebrow="Important" title="The recovery phrase is everything">
        <Callout tone="risk" title="If you lose it, nobody can restore your coins.">
          <p>
            When you create a wallet you get a list of words, the recovery phrase. Anyone who has it controls the wallet; if you lose it and your device,
            the wallet is gone. Swanomaly cannot reset a password, recover a phrase or reverse a transaction.
          </p>
        </Callout>
        <ul className="list-disc pl-24">
          <li>Write it on paper, and keep the paper somewhere safe. Do not photograph it, and do not store it in a cloud note or an email.</li>
          <li>Never type it on a website that asks for it, and never give it to anyone. We will never ask for it, in any message, from anyone.</li>
          <li>Transactions are final once they are in a block.</li>
        </ul>
      </Section>
      <Section id="addresses" eyebrow="Reference" title="Addresses and networks">
        <Facts
          items={[
            ["Testnet address", <>Starts with <code key="t">{NETWORK.addressPrefix}</code>. Holds tSWNM, which has no value.</>],
            ["Mainnet address", <>Starts with <code key="m">swnm1</code>. Does not exist yet: the mainnet has not launched.</>],
            ["Amounts", "Shown in SWNM. The smallest unit is the cygnet: 1 SWNM is 100,000,000 cygnets."],
            ["Fees", "A plain transfer has a fee floor of 1,760 cygnets."],
          ]}
        />
      </Section>

      <Section id="quantum" eyebrow="Security" title="Quantum protection">
        <p>
          Swanomaly accounts can move from a classical signature to a hybrid one that pairs it with a post-quantum signature (ML-DSA-65). In the web
          and mobile wallets, the Settings screen has a “Quantum protection” card that converts an account in two transactions, without changing its
          address.
        </p>
        <p className="text-14">
          This is new: it has been tried against a local test network and in a browser, and not yet widely. On the testnet, try it with test coins.
        </p>
      </Section>

      <Section id="privacy" eyebrow="Privacy" title="What we do and do not see">
        <ul className="list-disc pl-24">
          <li>We never receive your keys or your recovery phrase.</li>
          <li>Anything on the blockchain, addresses, amounts and transactions, is public and permanent. Think before you link your identity to an address.</li>
          <li>
            Details of what the wallets store and what the servers log are in the{" "}
            <Link href="/legal/privacy" className="underline">
              privacy notice
            </Link>
            .
          </li>
        </ul>
      </Section>
    </Page>
  );
}
