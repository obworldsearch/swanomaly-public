// Alerts (§17.5): rules and channels (in-app and signed webhooks; email is not available yet) and
// the in-app notifications.
import type { Metadata } from "next";

import { createRule } from "@/app/actions";
import { SecretForm } from "@/components/SecretForm";
import { Ledger, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date } from "@/lib/format";

export const metadata: Metadata = { title: "Alerts" };
export const dynamic = "force-dynamic";

const EVENTS = ["study.state_changed", "report.ready", "dataset.ready", "campaign.updated", "alert.triggered"];

type Rule = { id: string; events: string[]; channel: { type: string; url?: string }; created: number };

export default async function AlertsPage() {
  const [rules, notes] = await Promise.all([get<Rule[]>("/v1/alerts"), get<{ id: string; text: string; at: number; event: string }[]>("/v1/notifications")]);
  return (
    <>
      <Title intro="Webhooks are signed with HMAC-SHA-256 (header x-swanomaly-signature: t=…,v1=…) and carry the event, the object id and the time, never results.">Alerts</Title>
      {notes.ok ? (
        <Section title="Notifications">
          <Ledger head={["Event", "Message", "When"]} rows={notes.data.slice(0, 50).map((n) => [n.event, n.text, date(n.at)])} empty="No notifications." />
        </Section>
      ) : (
        <Problem status={notes.status} detail={notes.detail} />
      )}
      {rules.ok ? (
        <Section title="Rules">
          <Ledger head={["Events", "Channel", "Created"]} rows={rules.data.map((r) => [r.events.join(", "), r.channel.type === "webhook" ? `Webhook ${r.channel.url ?? ""}` : "In-app", date(r.created)])} empty="No rules: every event appears in-app." />
        </Section>
      ) : null}
      <Section title="New rule">
        <SecretForm action={createRule} submit="Create rule">
          <fieldset className="flex flex-col gap-4">
            <legend className="font-display">Events</legend>
            {EVENTS.map((e) => (
              <label key={e} className="flex items-center gap-8 text-14">
                <input type="checkbox" name="events" value={e} /> {e}
              </label>
            ))}
          </fieldset>
          <label className="field">
            <span>Webhook URL (HTTPS; leave empty for in-app)</span>
            <input name="webhook" type="url" />
          </label>
        </SecretForm>
      </Section>
    </>
  );
}
