// Wallet (§17.2): the three ways to hold SWNM, what "non-custodial" means here, hybrid addresses, and what to do with the recovery phrase.
// Laid out like a product page: a hero with the wallet card, the three apps, the address facts, the recovery phrase, the quantum protection.
import type { Metadata } from "next";
import Link from "next/link";

import { ButtonLink, Callout, Facts, Page, Section, Steps } from "@/components/blocks";
import { DeviceArt, WalletArt } from "@/components/LaunchArt";
import { LinkButton } from "@/components/LinkButton";
import { MAINNET, MAINNET_LIVE, companion, linkingOpen } from "@/lib/site";

import "../wow.css";

export const metadata: Metadata = {
  title: "Wallet",
  description: "Swanomaly wallets are non-custodial and hybrid: your keys are created and kept on your device, and every address needs two signatures. Web and desktop.",
};

const DEVICES = [
  {
    kind: "browser",
    tag: "Any browser",
    title: "Web wallet",
    text: "Runs in your browser. The wallet is stored in your browser’s own storage, encrypted with your password, and never leaves your device. The right choice on iPhone, where no app is offered yet.",
    state: "Opens in your browser",
    ready: true,
  },
  {
    kind: "laptop",
    tag: "Windows, Linux",
    title: "Desktop app",
    text: "Wallet and miner in one app. New versions come from the download page: check their signature before you install them.",
    state: "Signed builds appear on the download page",
    ready: false,
  },
  {
    kind: "phone",
    tag: "Android",
    title: "Android app",
    text: "A wallet for an Android phone, with the same keys and addresses as the web wallet. It cannot be downloaded yet.",
    state: "Not available yet",
    ready: false,
  },
] as const;

export default function Wallet() {
  const web = companion("wallet");
  return (
    <Page>
      <header className="lp-hero grain vignette">
        <div className="lp-hero-inner">
          <div className="lp-copy">
            <p className="t-eyebrow enter">Wallet</p>
            <h1 className="t-page enter enter-1">Your keys stay with you.</h1>
            <p className="t-lead enter enter-2">
              Swanomaly wallets are non-custodial. The keys are created on your device, kept on your device, and never sent to us. We cannot see them, and we cannot recover them. Every address needs two
              signatures, one classical and one post-quantum, so a break of either alone does not open it.
            </p>
            <ul className="lp-badges enter enter-2" role="list">
              <li>Non-custodial</li>
              <li>Hybrid: {MAINNET.signatures}</li>
              <li>24-word recovery phrase</li>
              <li>Web and desktop</li>
            </ul>
            <div className="actions enter enter-3">
              <LinkButton href={web} variant="primary" external arrow>
                Open the web wallet
              </LinkButton>
              <ButtonLink href="/download" variant="secondary">
                Desktop downloads
              </ButtonLink>
            </div>
          </div>
          <div className="lp-art enter enter-2">
            <WalletArt />
          </div>
        </div>
      </header>

      <Section id="ways" eyebrow="Choose" title="Three ways to hold your coins">
        <ul className="devices" role="list">
          {DEVICES.map((d) => (
            <li key={d.title} className="device reveal">
              <div className="device-art">
                <DeviceArt kind={d.kind} />
              </div>
              <p className="t-eyebrow">{d.tag}</p>
              <h3>{d.title}</h3>
              <p>{d.text}</p>
              <p className={`device-state${d.ready ? " is-ready" : ""}`}>{d.state}</p>
              <div className="device-action">
                {d.ready ? (
                  <LinkButton href={web} variant="secondary" external arrow>
                    Open
                  </LinkButton>
                ) : (
                  <Link href="/download" className="text-link">
                    Downloads and signatures
                  </Link>
                )}
              </div>
            </li>
          ))}
        </ul>
      </Section>

      <Section id="start" eyebrow="Three minutes" title="From nothing to an address">
        <Steps
          items={[
            ["Create", <p key="a">Open the web wallet or the app and choose a password. The keys are made on your device, both of them, in one go.</p>],
            [
              "Write down the 24 words",
              <p key="b">
                The app shows 24 words, the recovery phrase. Write them on paper, in two places. They are the only way back to your coins if you lose the device.
              </p>,
            ],
            ["Share your address", <p key="c">Copy the address, or show its code. It is safe to share: it only lets people pay you.</p>],
          ]}
        />
      </Section>

      <Section id="phrase" eyebrow="Important" title="The recovery phrase is everything">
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
          <li>A block that holds your transaction can still be replaced by another branch of the chain (a reorganisation). Each block added after it makes that less likely: for a large amount, wait for more of them (exchanges are advised to wait for 30, about one hour). Nobody can reverse a payment on request.</li>
        </ul>
      </Section>

      <Section id="addresses" eyebrow="Reference" title="Addresses and networks">
        <Facts
          items={[
            [
              "Mainnet address",
              <>
                Starts with <code key="m">{MAINNET.addressPrefix}</code>. Hybrid: spending needs both the {MAINNET.signatures.split(" and ")[0]} and the {MAINNET.signatures.split(" and ")[1]} signature.{" "}
                {MAINNET_LIVE
                  ? "Holds SWNM."
                  : linkingOpen()
                    ? "The mainnet has not started. The wallets open on the mainnet when it does. If you link a testnet address with --same-words, your payout goes to the mainnet address of the same 24 words."
                    : "The mainnet has not started. The wallets open on the mainnet when it does. If you linked a testnet address with --same-words, your payout goes to the mainnet address of the same 24 words."}
              </>,
            ],
            ["Same phrase, same addresses", `Every mainnet wallet derives its keys with coin type ${MAINNET.coinType.toLocaleString("en-US")}, so a recovery phrase gives the same addresses in every Swanomaly wallet.`],
            ["Amounts", "Shown in SWNM. The smallest unit is the cygnet: 1 SWNM is 100,000,000 cygnets."],
            ["Fees", "The fee floor is 10 cygnets per byte. A hybrid transfer (5,439 bytes) costs at least 54,390 cygnets, 0.0005439 SWNM. A classical transfer (178 bytes) costs at least 1,780 cygnets."],
          ]}
        />
      </Section>

      <Section id="quantum" eyebrow="Security" title="Quantum protection built in">
        <p>
          A mainnet address pairs a classical signature ({MAINNET.signatures.split(" and ")[0]}) with a post-quantum one ({MAINNET.signatures.split(" and ")[1]}). Both are checked by every node, and both are needed to
          move coins: if a future computer breaks one of them, the other still holds the door.
        </p>
        <p className="text-14">
          The address of a new wallet is hybrid from the start. The post-quantum library is young: it has been tried against local test networks and in a browser, not yet widely.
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
