// Support (§17.5): tickets and documentation.
import type { Metadata } from "next";

import { openTicket } from "@/app/actions";
import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date } from "@/lib/format";

export const metadata: Metadata = { title: "Support" };
export const dynamic = "force-dynamic";

type Ticket = { id: string; subject: string; status: string; messages: [string, number, string][] };

export default async function SupportPage({ searchParams }: { searchParams: Promise<{ done?: string; error?: string }> }) {
  const q = await searchParams;
  const tickets = await get<Ticket[]>("/v1/support/tickets");
  return (
    <>
      <Title intro="Ask us anything about your studies, campaigns, reports or the API. Never put passwords, keys or unsealed model data in a ticket.">Support</Title>
      <Notice done={q.done} error={q.error} />
      {tickets.ok ? (
        <Section title="Tickets">
          <Ledger
            head={["Subject", "Status", "Last message", "Updated"]}
            rows={tickets.data.map((t) => {
              const last = t.messages[t.messages.length - 1];
              return [t.subject, t.status, last ? last[2].slice(0, 120) : "", last ? date(last[1]) : ""];
            })}
            empty="No tickets."
          />
        </Section>
      ) : (
        <Problem status={tickets.status} detail={tickets.detail} />
      )}
      <Section title="Open a ticket">
        <form action={openTicket} className="flex max-w-[80ch] flex-col gap-12">
          <label className="field">
            <span>Subject</span>
            <input name="subject" required maxLength={200} />
          </label>
          <label className="field">
            <span>Message</span>
            <textarea name="text" required rows={6} maxLength={20000} />
          </label>
          <button type="submit" className="button self-start">
            Send
          </button>
        </form>
      </Section>
      <Section title="Documentation">
        <ul className="list-disc pl-16 text-14">
          <li>API reference: /v1/openapi.json on the enterprise API.</li>
          <li>Sealing a study input: the Swanomaly client tool (swanomaly-enterprise seal), described on each study page.</li>
          <li>Webhook signatures: HMAC-SHA-256 of &quot;timestamp.body&quot; with your rule&apos;s secret.</li>
        </ul>
      </Section>
    </>
  );
}
