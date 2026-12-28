// Wallet (§17.2): the three ways to hold SWNM, what "non-custodial" means here, hybrid addresses, and what to do with the recovery phrase.
import type { Metadata } from "next";
import Link from "next/link";

import { ButtonLink, Callout, Facts, Page, PageHero, Section, Steps } from "@/components/blocks";
import { readAddresses, sceneCrowd } from "@/lib/chain";
import { MAINNET, companion } from "@/lib/site";

export const metadata: Metadata = {
  title: "Wallet",
  description: "Swanomaly wallets are non-custodial and hybrid: your keys are created and kept on your device, and every address needs two signatures. Web and desktop.",
};
export const dynamic = "force-dynamic";

export default async function Wallet() {
  const web = companion("wallet");
  const addresses = await readAddresses();
  return (
    <Page>
      <PageHero
        title="Your keys stay with you."
        lead="A Swanomaly wallet is made on your device and stays there. We never see your keys, and we cannot bring them back. Every address needs two signatures, one classical and one post-quantum."
        scene={addresses ? { kind: "people", people: sceneCrowd(addresses) } : { kind: "bell" }}
        sceneKey={`people-${addresses ?? 0}`}
        hint={addresses ? `${addresses.toLocaleString("en-US")} addresses seen on the chain. Each sphere is one of them.` : undefined}
      >
        <ButtonLink href={web} external>
          Open the web wallet
        </ButtonLink>
        <ButtonLink href="/download" variant="secondary">
          Desktop app
        </ButtonLink>
      </PageHero>

      <Section id="ways" title="Choose yours" wide>
        <ul className="sims is-three" role="list">
          <li>
            <h3 className="v-h3">Web wallet</h3>
            <p>Runs in your browser, on any device, iPhone included. The wallet is stored in the browser&rsquo;s own storage, encrypted with your password, and never leaves it.</p>
            <p>
              <a className="v-link" href={web}>
                Open <span aria-hidden="true">→</span>
              </a>
            </p>
          </li>
          <li>
            <h3 className="v-h3">Desktop app</h3>
            <p>Wallet and miner in one window, for Windows and Linux. Check the signature of the file before you install it.</p>
            <p>
              <Link className="v-link" href="/download">
                Download <span aria-hidden="true">→</span>
              </Link>
            </p>
          </li>
          <li>
            <h3 className="v-h3">Android app</h3>
            <p>The same keys and addresses as the web wallet. It cannot be downloaded yet.</p>
            <p className="v-faint">Not available yet</p>
          </li>
        </ul>
      </Section>

      <Section id="start" title="Three minutes to an address">
        <Steps
          items={[
            ["Create", <p key="a">Open the web wallet or the app and choose a password. The keys are made on your device, both of them, in one go.</p>],
            ["Write down the 24 words", <p key="b">This is the recovery phrase. Write it on paper, in two places. It is the only way back to your coins if you lose the device.</p>],
            ["Share your address", <p key="c">Copy the address, or show its code. It is safe to share: it only lets people pay you.</p>],
          ]}
        />
      </Section>

      <Section id="phrase" title="The recovery phrase is everything">
        <Callout tone="risk" title="If you lose it, nobody can restore your coins.">
          <p>
            When you create a wallet you get a list of words, the recovery phrase. Anyone who has it controls the wallet; if you lose it and your device, the wallet is gone. Swanomaly cannot reset a
            password, recover a phrase or reverse a transaction.
          </p>
        </Callout>
        <ul className="list-disc pl-24">
          <li>Write it on paper, and keep the paper somewhere safe. Do not photograph it, and do not store it in a cloud note or an email.</li>
          <li>Never type it on a website that asks for it, and never give it to anyone. We will never ask for it, in any message, from anyone.</li>
          <li>Restore it once on a fresh device or browser profile, and check that the same address appears, before you trust the wallet with more than a test amount.</li>
          <li>A block that holds your transaction can still be replaced by another branch of the chain (a reorganization). Each block added after it makes that less likely: for a large amount, wait for more of them (exchanges are advised to wait for 30, about one hour). Nobody can reverse a payment on request.</li>
        </ul>
      </Section>

      <Section id="addresses" title="Addresses and networks">
        <Facts
          items={[
            [
              "Mainnet address",
              <>
                Starts with <code key="m">{MAINNET.addressPrefix}</code>. Hybrid: spending needs both the {MAINNET.signatures.split(" and ")[0]} and the {MAINNET.signatures.split(" and ")[1]} signature.{" "}
                Holds SWNM.
              </>,
            ],
            ["Same phrase, same addresses", `Every mainnet wallet derives its keys with coin type ${MAINNET.coinType.toLocaleString("en-US")}, so a recovery phrase gives the same addresses in every Swanomaly wallet.`],
            ["Amounts", "Shown in SWNM. The smallest unit is the cygnet: 1 SWNM is 100,000,000 cygnets."],
            ["Fees", "The fee floor is 10 cygnets per byte. A hybrid transfer (5,439 bytes) costs at least 54,390 cygnets, 0.0005439 SWNM. A classical transfer (178 bytes) costs at least 1,780 cygnets."],
          ]}
        />
      </Section>

      <Section id="quantum" title="Quantum protection built in">
        <p>
          A mainnet address pairs a classical signature ({MAINNET.signatures.split(" and ")[0]}) with a post-quantum one ({MAINNET.signatures.split(" and ")[1]}). Both are checked by every node, and both are needed to
          move coins: if a future computer breaks one of them, the other still holds the door.
        </p>
        <p className="text-14">
          The address of a new wallet is hybrid from the start. The post-quantum library is young: it has been tried against local test networks and in a browser, not yet widely.
        </p>
      </Section>

      <Section id="privacy" title="What we do and do not see">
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
