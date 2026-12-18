// About (§17.2): the idea, the principles the project holds itself to, and a summary of the safety policy (§11).
import type { Metadata } from "next";
import Link from "next/link";

import { Cards, Card, Page, PageHero, Section } from "@/components/blocks";

export const metadata: Metadata = { title: "About", description: "What Swanomaly is for, the principles it holds itself to, and what it will never do." };

export default function About() {
  return (
    <Page>
      <PageHero
        eyebrow="About"
        title="Mining that explores the rare"
        lead="Swanomaly turns the work of mining into rare-scenario exploration in deterministic scientific simulations. Every winning attempt is public and anyone can replay it. A rare scenario produced by a model is not a scientific finding, and none is claimed."
        seed={17}
      />

      <Section id="idea" eyebrow="The idea" title="Why simulations, why rare events" narrow>
        <p>
          Risk is decided in the tails: the heatwave nobody has seen, the blackout that cascades, the storm that comes once in a thousand years. Models of
          these events exist, but exploring their rare corners costs a great deal of computing. A proof-of-work chain already pays people to spend computing
          power on a search. Swanomaly points that search at something that can be studied, and lets every node replay the winning attempt so that nobody
          has to be trusted to say it was real.
        </p>
        <p>
          <Link href="/how-it-works" className="underline">
            How it works
          </Link>{" "}
          explains the draw, the search and the replay.
        </p>
      </Section>
      <Section id="principles" eyebrow="Principles" title="What we hold ourselves to">
        <Cards>
          <Card title="Honest about limits">
            <p>
              We say what is not proven: the replay rules are new and not yet audited, and the accuracy of the model trained by mining is not measured on this network yet. We claim no discovery, and we promise no result and no return.
            </p>
          </Card>
          <Card title="Simple, verifiable consensus">
            <p>
              The rules that decide who is paid are published, and any node can check a block by replaying it. No committee takes part. Heavy machinery, such
              as rare-event algorithms or AI analysts, stays on the project’s own servers.
            </p>
          </Card>
          <Card title="Public attempts, no rights over results">
            <p>
              Winning attempts and the shares nodes replay are public. Miners get their rewards and no right over any result, and no miner is named on a
              discovery.
            </p>
          </Card>
          <Card title="No unsourced science">
            <p>Every parameter of a table cites its source. A value without a source is marked open and the table stays off.</p>
          </Card>
          <Card title="Humans decide">
            <p>The AI proposes. Only the founder confirms a discovery, the protocol and the miners never announce one, and publishing anything about one is a deliberate act.</p>
          </Card>
          <Card title="Keys stay yours">
            <p>Wallets are non-custodial. We never hold your coins and never ask for your recovery phrase.</p>
          </Card>
        </Cards>
      </Section>
      <Section id="safety" eyebrow="Safety" title="What we will never build" narrow>
        <p>
          Swanomaly studies natural hazards, accidents and systemic failures to help prevent harm. It never builds a table whose output would help someone
          cause harm, whoever asks and whatever they pay. Weapons, pathogen enhancement, toxic synthesis, attack planning, cyber offence, surveillance of
          individuals and manipulation campaigns are prohibited outright. Health, biology, chemistry and cyber subjects stay at population, system or
          aggregate level; sensitive work goes through a Safety Review Board.
        </p>
        <p>
          <Link href="/legal/safety" className="underline">
            Read the safety policy
          </Link>
          .
        </p>
      </Section>
    </Page>
  );
}
