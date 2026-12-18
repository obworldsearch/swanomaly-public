// Home (§17.5): licensed tables, active campaigns, recent reports, alerts, usage against quota.
import Link from "next/link";

import { Ledger, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date, share } from "@/lib/format";

export const dynamic = "force-dynamic";

type Home = {
  licensed_tables: { table: string; until: number }[];
  active_campaigns: { id: string; table: string; state: string }[];
  recent_reports: { id: string; title: string; created: number }[];
  unread_alerts: number;
  open_studies: number;
  usage: { usage: { month: string; meters: Record<string, number> }; quotas: Record<string, number> } | null;
};

export default async function HomePage() {
  const [me, home] = await Promise.all([get<{ organisation: string; role: string | null }>("/v1/me"), get<Home>("/v1/home")]);
  if (!me.ok) return <Problem status={me.status} detail={me.detail} />;
  if (!home.ok) return <Problem status={home.status} detail={home.detail} />;
  const h = home.data;
  const meters = h.usage ? Object.entries(h.usage.usage.meters) : [];
  return (
    <>
      <Title intro={`Signed in to ${me.data.organisation}${me.data.role ? ` as ${me.data.role}` : ""}.`}>Home</Title>
      <div className="mb-24 grid gap-16 md:grid-cols-3">
        <Link href="/studies" className="rounded-sm border border-hairline p-16">
          <div className="text-36 font-display">{h.open_studies}</div>
          <div className="text-14 text-text-secondary">open studies</div>
        </Link>
        <Link href="/alerts" className="rounded-sm border border-hairline p-16">
          <div className="text-36 font-display">{h.unread_alerts}</div>
          <div className="text-14 text-text-secondary">unread alerts</div>
        </Link>
        <Link href="/campaigns" className="rounded-sm border border-hairline p-16">
          <div className="text-36 font-display">{h.active_campaigns.length}</div>
          <div className="text-14 text-text-secondary">active campaigns</div>
        </Link>
      </div>
      <Section title="Licensed tables">
        <Ledger head={["Table", "Licence until"]} rows={h.licensed_tables.map((l) => [l.table, date(l.until)])} empty="No licensed tables yet." />
      </Section>
      <Section title="Recent reports">
        <Ledger head={["Report", "Created"]} rows={h.recent_reports.map((r) => [<Link key={r.id} href={`/reports/${r.id}`}>{r.title}</Link>, date(r.created)])} empty="No reports yet." />
      </Section>
      {h.usage ? (
        <Section title={`Usage in ${h.usage.usage.month}`}>
          <Ledger
            head={["Meter", "Used", "Quota", "Share"]}
            rows={meters.map(([m, used]) => {
              const quota = h.usage?.quotas[m];
              return [m.replaceAll("_", " "), used.toLocaleString("en-GB"), quota === undefined ? "none" : quota.toLocaleString("en-GB"), quota === undefined ? "n/a" : share(used, quota)];
            })}
            empty="No usage this month."
          />
        </Section>
      ) : null}
    </>
  );
}
