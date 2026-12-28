// Swanomaly Enterprise (§17.2, §15). No form is collected by this website: the way to reach the project is the contact page.
import type { Metadata } from "next";
import Link from "next/link";

import { simOf } from "@swanomaly/ui/stage/sims";

import { ButtonLink, Callout, Card, Cards, Page, PageHero, Section } from "@/components/blocks";

export const metadata: Metadata = { title: "Enterprise", description: "Fund scientific simulations in SWNM, and the studies planned for organizations that manage risk." };

const market = simOf(15001);

export default function Enterprise() {
  return (
    <Page>
      <PageHero
        title="Fund the simulations your risks depend on"
        lead="An energy company could fund research into solar storms, an insurer could sponsor extreme-weather simulations. Miners run them, and anyone can check the results. We are preparing the first pilots."
        scene={market.kind === null ? undefined : { kind: "sim", sim: market.kind, group: market.group }}
        hint="An animated illustration of one simulation, a market crash.">
        <ButtonLink href="/contact">Contact us</ButtonLink>
      </PageHero>

      <Section id="campaigns" title="Research campaigns, paid in SWNM">
        <ul>
          <li>Organizations fund research campaigns in SWNM.</li>
          <li>Miners provide the decentralized computing power.</li>
          <li>Sponsorships fund additional rewards for the miners who take part.</li>
          <li>Results are independently verifiable: every winning run can be run again.</li>
        </ul>
        <p>
          Our target is a first pilot campaign by the end of June 2027, subject to technical validation and to partners taking part. The step before and the step after are on the <Link href="/roadmap#sponsored">roadmap</Link>. If your
          organization would like to be one of the first, <Link href="/contact">write to us</Link>.
        </p>
      </Section>
      <Section id="for" title="Organizations that carry tail risk">
        <Cards cols={2}>
          <Card title="Reinsurers, insurers and brokers">
            <p>Event sets and exceedance curves to stress a portfolio against scenarios beyond the historical record.</p>
          </Card>
          <Card title="Grid operators and utilities">
            <p>Cascading-failure and extreme-weather scenarios on synthetic and reference networks.</p>
          </Card>
          <Card title="Infrastructure owners, cities and regions">
            <p>Stress ranges for planning, with the limits of the model stated next to every figure.</p>
          </Card>
          <Card title="Research labs and NGOs">
            <p>Sponsored campaigns on public tables, and private compute for studies under review.</p>
          </Card>
        </Cards>
      </Section>
      <Section id="offer" title="Studies, curves and private compute">
        <Callout tone="info" title="Not available yet">
          <p>An API server for this platform exists in a development version. It is not hosted, so no study, data set, private compute or timestamp service is offered today, and no price or date is set. No confidential processing on attested hardware is offered or claimed. What follows is the plan.</p>
        </Callout>
        <ul className="list-disc pl-24">
          <li>Exceedance curves and return levels with confidence intervals, for licensed tables.</li>
          <li>Sponsored campaigns on public tables: a sponsor raises a table’s draw weight for a time. The weight a sponsor adds to one table is capped at 5 % of the draw, and all sponsorships together at 40 %; with six simulations of equal weight, a sponsorship can raise one of them from about 16.7 % to about 20.8 % of the draw at the most.</li>
          <li>Private compute for studies under review, inside the project’s private platform.</li>
        </ul>
        <Callout tone="note" title="Simulation-based insight. Not a real-world forecast.">
          <p>
            Outputs describe events in models, not facts about the world. Where a model was compared with real data, the gaps are published with the table.
          </p>
        </Callout>
        <p className="text-14">
          Client work is done in the project’s own compute environment, apart from the public network, where winning attempts are public. Nothing is collected from this website: it has no form and no
          account. To talk about a study, use the{" "}
          <Link href="/contact" className="underline">
            contact page
          </Link>
          .
        </p>
      </Section>
    </Page>
  );
}
