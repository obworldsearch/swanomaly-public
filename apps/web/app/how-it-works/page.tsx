// How it works (§17.2): the six chapters as a scroll-driven story (each chapter pins its drawing while its text resolves; where
// scroll-linked animation is not available the chapters simply stack), then "Watch a proof replayed" (an interactive piece over
// recorded blocks), then a short FAQ. Every statement comes from the specification (an internal working paper sections 1 to 5, 7, 11).
import type { Metadata } from "next";
import Link from "next/link";
import type { ReactNode } from "react";

import { AiArt, DrawArt, ReplayArt, RevealArt, SearchArt, StudyArt } from "@/components/StoryArt";
import { ButtonLink, Callout, Faq, Page, PageHero, Section } from "@/components/blocks";
import { PageArt } from "@/components/PageArt";
import { ProofReplay } from "@/components/ProofReplay";
import { LinkButton } from "@/components/LinkButton";
import { MAINNET_LIVE, companion } from "@/lib/site";

import "./story.css";

export const metadata: Metadata = {
  title: "How it works",
  description: "How a Swanomaly block is made: a table is drawn, miners search, the winning attempt is public, every node replays it. Watch a recorded proof replayed.",
};

interface Chapter {
  title: string;
  paragraphs: string[];
  art: ReactNode;
  /** A word for the margin, not a claim: what this chapter is about, in a few words. */
  tag: string;
}

const CHAPTERS: Chapter[] = [
  {
    title: "The Draw",
    tag: "One table per block",
    art: <DrawArt />,
    paragraphs: [
      "Every block, the protocol draws one simulation “table” at random from the set of active simulation tables, spanning domains such as weather, cyclones, space weather, space, finance and particle physics.",
      "Every miner in the world works on the same table for that block. The next block draws again.",
    ],
  },
  {
    title: "The Search",
    tag: "Rare beats common",
    art: <SearchArt />,
    paragraphs: [
      "A mining attempt takes the block template, which already names the miner’s address, and a nonce. It derives a seed from them, runs the table's simulator and measures how extreme the simulated event is.",
      "A block is won when the event is rarer than the current difficulty and a small hash condition also passes. More mining power raises the bar, so the network explores ever rarer extremes.",
    ],
  },
  {
    title: "The Reveal",
    tag: "Nothing is hidden",
    art: <RevealArt />,
    paragraphs: [
      "The winning attempt is public. The block header carries its nonce and its trace digest in the clear, next to the miner, the reward and a rarity level.",
      "Anyone can run the table's simulator on that nonce and look at the result. Attempts are public by design: a table whose output should not be published is not part of launch.",
    ],
  },
  {
    title: "The Replay",
    tag: "No one is trusted",
    art: <ReplayArt />,
    paragraphs: [
      "Every full node runs the winning attempt again, and every paid share too, before it accepts a block. It accepts the block only if the event is rare enough, the hash condition holds and the trace digest matches the header. No committee, gateway or vault takes part in deciding that a block is valid.",
      "Near-winning attempts (shares) are paid by the block of their own round: it lists at most 128 of them, and every node replays each one. Half of each share’s value goes to its miner, half to the builder of the block. A reward does not depend only on finding a block.",
    ],
  },
  {
    title: "The AI",
    tag: "Trained by every block, graded every 720",
    art: <AiArt />,
    paragraphs: [
      "Each trained table has a small model whose state is part of the chain’s state. After each block every node applies the same deterministic training step, in integer arithmetic, to examples the chain itself selects, so the next state of the model follows from the chain. The mainnet has seven mined tables and eight training tasks: the eighth, SPA-10, is never mined and takes a step with every block. On the mainnet the examples are records of a real public data file that is fixed when the network starts; on the public testnet they are simulator runs the node has already replayed. No gradient is sent over the network. Mining does not compute the step. A miner who also runs a full node on the same computer computes it there, as any node does.",
      "The model is scored on records that the chain's training steps never draw, against a stated baseline, and the score and the baseline are published as measurements, in windows of 720 blocks. Scoring starts at block 720, so until the first window closes there is no score to show. Small open models learn modest, verified patterns on real public data, scored on held-out data, never a discovery. Earlier tests of the training on simulator runs measured a very small benefit. We promise no result, and a model score is never a discovery: it decides and confirms nothing.",
      "The AI page of this site (in the menu) tells the whole story: the eight models, what each learns, and how each is graded.",
    ],
  },
  {
    title: "The Study",
    tag: "Humans decide",
    art: <StudyArt />,
    paragraphs: [
      "Every winning attempt is public, so anyone can study it. No automated analysis of the attempts runs today; such a tool would stay outside the protocol.",
      "A rare scenario in a simulation is a candidate, however rare. It becomes a discovery only when four things hold: it is physically plausible under the table's validated model, it is not in the catalogues and the literature we can check, an independent implementation reproduces it, and an expert outside the project confirms it in writing. Only the founder confirms a discovery, with two keys. The protocol and the miners never announce one, and miners get their rewards and no right over any result. None is confirmed today.",
    ],
  },
];

const FAQ: Array<{ q: string; a: string }> = [
  { q: "Can anyone see the simulated events?", a: "Yes. A winning attempt is public: its nonce and trace digest are in the block header, and anyone can run the table's simulator on them. Tables whose output should not be published are not part of launch." },
  { q: "Can I check a block myself?", a: "Yes. Run the table's engine on the block's nonce and compare the result with the header. A replay costs one simulator run. The specification estimates about 10 ms on the slowest tables, a figure still to be measured." },
  { q: "Do I need a pool?", a: "No. A block pays up to 128 shares of its own round. Pools are allowed all the same." },
  { q: "Does mining train an AI?", a: "It is part of the protocol, but mining does not do it: every full node runs the same integer training step, on records of a real public data file for each of the eight training tasks (seven on the mined tables, and SPA-10, which is never mined), and the model’s accuracy on held-out records is published against a baseline once scoring starts at block 720. Small open models learn modest, verified patterns, never a discovery. We promise no result from it." },
  { q: "Is this a forecast of real events?", a: "No. Results are simulation-based insight, not real-world forecasts." },
  { q: "How rare is a block?", a: "Rarity is shown in bits: a rarity of k bits means about 1 in 2^k attempts." },
];

export default function HowItWorks() {
  return (
    <Page>
      <div className="story-progress" aria-hidden="true" />
      <PageHero
        eyebrow="How it works"
        title="From a draw to a verified block"
        lead="Six chapters, from the table the protocol draws to the replay every node runs. Scroll, or jump straight to the proof."
        seed={2}
      >
        <ButtonLink href="#c0" arrow>
          Start the story
        </ButtonLink>
        <ButtonLink href="#replay" variant="secondary">
          Watch a proof replayed
        </ButtonLink>
      </PageHero>

      <Section id="status" eyebrow="Before you start" title="The rules of the new network">
        <Callout tone="info">
          <p>
            This page describes the rules of the mainnet, public replay. {MAINNET_LIVE ? "" : "The mainnet has not started. "}The on-chain model (chapter 5) is in the protocol, and no score exists until its first window closes.
          </p>
        </Callout>
      </Section>

      <div className="story">
        <div className="story-sky" aria-hidden="true">
          <PageArt seed={61} full className="sky-far" />
          <PageArt seed={62} full className="sky-near" />
        </div>
        {CHAPTERS.map((c, i) => (
          <section key={c.title} className="chapter" aria-labelledby={`c${i}`}>
            <div className="chapter-ghost" aria-hidden="true">
              {String(i + 1).padStart(2, "0")}
            </div>
            <div className="wrap chapter-pin">
              <div className="chapter-copy">
                <p className="t-eyebrow rz rz-1">
                  Chapter {i + 1} of {CHAPTERS.length} · {c.tag}
                </p>
                <h2 id={`c${i}`} className="t-headline rz rz-2">
                  {c.title}
                </h2>
                {c.paragraphs.map((p, k) => (
                  <p key={p.slice(0, 24)} className={`chapter-text rz rz-${k + 3}`}>
                    {p}
                  </p>
                ))}
                {i === 3 ? (
                  <p className="rz rz-5">
                    <Link href="#replay" className="text-link">
                      Watch a proof replayed
                    </Link>
                  </p>
                ) : null}
              </div>
              <div className="chapter-art rz-art">{c.art}</div>
            </div>
          </section>
        ))}
      </div>

      <Section
        id="replay"
        eyebrow="Interactive"
        title="Watch a proof replayed"
        lead="Pick a recorded block and follow it from the winning attempt to the verdict. Every figure is that block’s own."
      >
        <ProofReplay />
      </Section>

      <Section id="questions" eyebrow="Questions" title="The short answers">
        <Faq items={FAQ.map(({ q, a }) => ({ q, a: <p>{a}</p> }))} />
        <p>
          More in the <Link href="/faq">FAQ</Link>.
        </p>
      </Section>

      <section className="closing grain vignette" aria-label="Next steps">
        <div className="wrap closing-inner">
          <h2 className="t-display">
            Check a block yourself<span className="dot">.</span>
          </h2>
          <p className="t-lead">Mine, or open the explorer and replay a real block.</p>
          <div className="actions">
            <LinkButton href="/mine" variant="primary" magnetic arrow>
              Start mining
            </LinkButton>
            <LinkButton href={companion("explorer")} variant="secondary" external>
              Open the explorer
            </LinkButton>
          </div>
        </div>
      </section>
    </Page>
  );
}
