// Audit log (§17.5): every tenant action, exportable. The chain is hash-linked; the export is
// JSON Lines that verify on their own.
import type { Metadata } from "next";

import { Ledger, Title } from "@/components/ui";
import { date } from "@/lib/format";
import { download } from "@/lib/api";

export const metadata: Metadata = { title: "Audit log" };
export const dynamic = "force-dynamic";

type Entry = { seq: number; at: number; actor: string; action: string; target: string; allowed: boolean };

export default async function AuditPage() {
  const res = await download("/v1/audit");
  if (!res.ok) {
    return (
      <>
        <Title>Audit log</Title>
        <p role="alert" className="text-14">
          {res.status === 403 ? "Your role does not allow reading the audit log." : "The audit log is not available right now."}
        </p>
      </>
    );
  }
  const entries: Entry[] = (await res.text())
    .split("\n")
    .filter((l) => l.trim() !== "")
    .map((l) => JSON.parse(l) as Entry)
    .reverse();
  return (
    <>
      <Title intro="Every action in your tenant, allowed or refused, in a hash-chained log. Export it as JSON Lines.">Audit log</Title>
      <p className="mb-16">
        <a className="button" href="/audit/export">
          Export (JSON Lines)
        </a>
      </p>
      <Ledger
        head={["#", "When", "Who", "Action", "Object", "Allowed"]}
        rows={entries.slice(0, 200).map((e) => [String(e.seq), date(e.at), e.actor, e.action, e.target, e.allowed ? "yes" : "refused"])}
        empty="No entries."
      />
    </>
  );
}
