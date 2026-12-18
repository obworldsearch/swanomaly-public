// Billing (§17.5): quotes and invoices. Every engagement is quoted individually in V1 (§15.6).
import type { Metadata } from "next";

import { Ledger, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date, money } from "@/lib/format";

export const metadata: Metadata = { title: "Billing" };
export const dynamic = "force-dynamic";

type Quote = { id: string; currency: string; status: string; valid_until: number; lines: { description: string }[] };
type Invoice = { id: string; number: string | null; month: string; currency: string; total: number; status: string };

export default async function BillingPage() {
  const r = await get<{ quotes: Quote[]; invoices: Invoice[] }>("/v1/billing");
  if (!r.ok) return <Problem status={r.status} detail={r.detail} />;
  return (
    <>
      <Title intro="Campaigns and studies are sold on a custom quote. Invoices list fixed and metered lines; payment instructions come with each invoice.">Billing</Title>
      <Section title="Quotes">
        <Ledger head={["Quote", "Lines", "Status", "Valid until"]} rows={r.data.quotes.map((q) => [q.id, q.lines.map((l) => l.description).join("; "), q.status, date(q.valid_until)])} empty="No quotes." />
      </Section>
      <Section title="Invoices">
        <Ledger
          head={["Number", "Month", "Total", "Status", ""]}
          rows={r.data.invoices.map((i) => [i.number ?? "", i.month, money(i.total, i.currency), i.status, <a key="csv" href={`/billing/invoices/${i.id}/csv`}>CSV</a>])}
          empty="No invoices."
        />
      </Section>
    </>
  );
}
