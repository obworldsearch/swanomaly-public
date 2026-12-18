// API (§17.5): clients and keys, scopes, usage, the OpenAPI reference.
import type { Metadata } from "next";

import { createClient, revokeClient } from "@/app/actions";
import { SecretForm } from "@/components/SecretForm";
import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date, share } from "@/lib/format";

export const metadata: Metadata = { title: "API" };
export const dynamic = "force-dynamic";

const SCOPES = ["studies:read", "studies:write", "reports:read", "reports:write", "datasets:read", "campaigns:read", "campaigns:write", "catalog:read", "usage:read", "billing:read", "audit:read", "alerts:write", "scim"];

type Client = { client_id: string; name: string; scopes: string[]; created: number; revoked: boolean };

export default async function ApiPage({ searchParams }: { searchParams: Promise<{ done?: string; error?: string }> }) {
  const q = await searchParams;
  const [clients, usage] = await Promise.all([get<Client[]>("/v1/api-clients"), get<{ usage: { month: string; meters: Record<string, number> }; quotas: Record<string, number> }>("/v1/usage")]);
  return (
    <>
      <Title intro="OAuth 2.0 client credentials: POST /oauth/token with grant_type=client_credentials, your client id and secret. Access tokens last one hour. The reference is at /v1/openapi.json on the API.">
        API
      </Title>
      <Notice done={q.done} error={q.error} />
      {clients.ok ? (
        <Section title="Clients">
          <Ledger
            head={["Client id", "Name", "Scopes", "Created", ""]}
            rows={clients.data.map((c) => [
              <code key="id" className="font-mono text-12">
                {c.client_id}
              </code>,
              c.name,
              c.scopes.join(" "),
              date(c.created),
              c.revoked ? (
                "Revoked"
              ) : (
                <form key="r" action={revokeClient}>
                  <input type="hidden" name="id" value={c.client_id} />
                  <button type="submit" className="button">
                    Revoke
                  </button>
                </form>
              ),
            ])}
            empty="No API clients."
          />
        </Section>
      ) : (
        <Problem status={clients.status} detail={clients.detail} />
      )}
      <Section title="New client">
        <SecretForm action={createClient} submit="Create client">
          <label className="field">
            <span>Name</span>
            <input name="name" required maxLength={100} />
          </label>
          <fieldset className="flex flex-wrap gap-12">
            <legend className="font-display">Scopes (never more than your role allows)</legend>
            {SCOPES.map((s) => (
              <label key={s} className="flex items-center gap-4 text-14">
                <input type="checkbox" name="scopes" value={s} /> {s}
              </label>
            ))}
          </fieldset>
        </SecretForm>
      </Section>
      {usage.ok ? (
        <Section title={`Usage in ${usage.data.usage.month}`}>
          <Ledger
            head={["Meter", "Used", "Quota", "Share"]}
            rows={Object.entries(usage.data.usage.meters).map(([m, used]) => {
              const quota = usage.data.quotas[m];
              return [m.replaceAll("_", " "), used.toLocaleString("en-GB"), quota === undefined ? "none" : quota.toLocaleString("en-GB"), quota === undefined ? "n/a" : share(used, quota)];
            })}
            empty="No usage this month."
          />
        </Section>
      ) : null}
    </>
  );
}
