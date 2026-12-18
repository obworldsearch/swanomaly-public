// Contact (§17.2): the channels the founder has opened. A channel that is not set is not shown, and nothing is invented.
import type { Metadata } from "next";
import type { ReactNode } from "react";
import Link from "next/link";

import { Callout, Facts, Page, PageHero, Section } from "@/components/blocks";
import { contact } from "@/lib/contact";

export const metadata: Metadata = { title: "Contact", description: "How to reach the Swanomaly project: questions, bugs, security reports and privacy requests." };
export const dynamic = "force-dynamic";

export default function Contact() {
  const c = contact();
  const rows: Array<readonly [string, ReactNode]> = [];
  if (c.email) rows.push(["Questions and bug reports", <a key="e" href={`mailto:${c.email}`}>{c.email}</a>]);
  if (c.securityEmail) rows.push(["Security reports (private)", <a key="s" href={`mailto:${c.securityEmail}`}>{c.securityEmail}</a>]);
  if (c.privacyEmail) rows.push(["Privacy and your rights", <a key="p" href={`mailto:${c.privacyEmail}`}>{c.privacyEmail}</a>]);
  if (c.discord) rows.push(["Community", <a key="d" href={c.discord} rel="noopener noreferrer">Discord server</a>]);
  if (c.x) rows.push(["News", <a key="x" href={c.x} rel="noopener noreferrer">The project on X</a>]);
  return (
    <Page>
      <PageHero eyebrow="Contact" title="Get in touch" lead="Questions, bug reports, security problems, privacy requests. Choose the channel that fits."
        seed={21}
      />
      <Section id="channels" eyebrow="Channels" title="Choose the channel that fits">
        {rows.length > 0 ? (
          <Facts items={rows} />
        ) : (
          <Callout tone="info" title="Channels are being opened">
            <p>The project’s contact channels are being published on this page. Nothing is collected from this website in the meantime: it has no form and no account.</p>
          </Callout>
        )}
        {!c.email ? (
          <p>
            Email addresses are being published. Until then, ask your questions on the Discord server. Never post a security problem, a recovery phrase or private data there.
          </p>
        ) : null}
        <ul>
          <li>
            <strong>Security problems</strong>: please read the{" "}
            <Link href="/security">
              security page
            </Link>{" "}
            first, and report privately.
          </li>
          <li>
            <strong>Organisations</strong> that manage risk: see{" "}
            <Link href="/enterprise">
              Enterprise
            </Link>
            .
          </li>
          <li>
            <strong>Quick answers</strong>: the{" "}
            <Link href="/faq">
              FAQ
            </Link>{" "}
            and the{" "}
            <Link href="/docs">
              documentation
            </Link>
            .
          </li>
          <li>
            <strong>Be careful</strong>: we never ask for your recovery phrase, your password or a payment to “unlock” coins. Anyone who
            does is not us.
          </li>
        </ul>
      </Section>
    </Page>
  );
}
