"use server";
// Form actions of the portal. They run on the server with the caller's identity and redirect back
// with a plain-English notice; the API enforces roles, quotas and the safety screening.
import { cookies } from "next/headers";
import { redirect } from "next/navigation";

import { post } from "@/lib/api";
import { NOTICE_COOKIE, NOTICE_SECONDS, encodeNotice } from "@/lib/notice";
import { segment } from "@/lib/path";

function text(fd: FormData, name: string): string {
  const v = fd.get(name);
  return typeof v === "string" ? v.trim() : "";
}

async function back(path: string, r: { ok: true } | { ok: false; detail: string }, done: string): Promise<void> {
  // The notice goes in a cookie set here, not in the address: an address anyone can write must not be able to put text on the page (E-3).
  const value = r.ok ? encodeNotice("done", done) : encodeNotice("error", r.detail);
  (await cookies()).set(NOTICE_COOKIE, value, { httpOnly: true, sameSite: "lax", path: "/", maxAge: NOTICE_SECONDS, secure: process.env.NODE_ENV === "production" });
  redirect(path);
}

function key(): string {
  return crypto.randomUUID();
}

export async function requestStudy(fd: FormData): Promise<void> {
  const r = await post<{ id: string }>(
    "/v1/studies",
    {
      title: text(fd, "title"),
      model: text(fd, "model"),
      prohibited: fd.getAll("prohibited").filter((v): v is string => typeof v === "string"),
      real_asset: fd.get("real_asset") === "yes",
      owner_authorised: fd.get("owner_authorised") === "yes",
    },
    key(),
  );
  if (r.ok) await back(`/studies/${segment(r.data.id)}`, r, "Study requested. Seal your model with the client tool and upload it.");
  await back("/studies", r, "");
}

export async function withdrawStudy(fd: FormData): Promise<void> {
  const id = segment(text(fd, "id"));
  await back(`/studies/${id}`, await post(`/v1/studies/${id}/withdraw`, {}), "Withdrawal sent to the Private Compute Cluster.");
}

export async function orderCampaign(fd: FormData): Promise<void> {
  const r = await post<{ id: string }>(
    "/v1/campaigns",
    {
      table_id: Number(text(fd, "table_id")),
      table: text(fd, "table").toUpperCase(),
      duration_blocks: Number(text(fd, "duration_blocks")),
      budget: Math.round(Number(text(fd, "budget_swnm")) * 1e8),
    },
    key(),
  );
  if (r.ok) await back(`/campaigns/${segment(r.data.id)}`, r, "Campaign ordered. We will send the order form for signature.");
  await back("/campaigns", r, "");
}

export async function createReport(fd: FormData): Promise<void> {
  const kind = text(fd, "kind");
  const id = text(fd, "id");
  const source = kind === "card" ? { type: "card", release: id } : { type: "study", study: id };
  const r = await post<{ id: string }>("/v1/reports", { source }, key());
  if (r.ok) await back(`/reports/${segment(r.data.id)}`, r, "Report ready.");
  await back("/reports", r, "");
}

export async function createSchedule(fd: FormData): Promise<void> {
  const kind = text(fd, "kind");
  const id = text(fd, "id");
  const source = kind === "card" ? { type: "card", release: id } : { type: "study", study: id };
  await back("/reports", await post("/v1/report-schedules", { source, title: text(fd, "title"), every_days: Number(text(fd, "every_days")) }, key()), "Report scheduled.");
}

export async function createDataset(fd: FormData): Promise<void> {
  await back("/datasets", await post("/v1/datasets", { study: text(fd, "study"), content: text(fd, "content") }, key()), "Extract ready.");
}

export async function datasetLink(fd: FormData): Promise<void> {
  const r = await post<{ url: string }>(`/v1/datasets/${segment(text(fd, "id"))}/link`, {});
  if (r.ok) redirect(r.data.url);
  await back("/datasets", r, "");
}

/** What a form that creates a secret shows once. */
export type SecretState = { message?: string; secret?: string; error?: string };

export async function createRule(_prev: SecretState, fd: FormData): Promise<SecretState> {
  const webhook = text(fd, "webhook");
  const events = fd.getAll("events").filter((v): v is string => typeof v === "string");
  const r = await post<{ channel: { type: string; secret?: string } }>("/v1/alerts", { events, webhook: webhook || null }, key());
  if (!r.ok) return { error: r.detail };
  return r.data.channel.secret
    ? { message: "Webhook created. Copy its signing secret now: it is not shown again.", secret: r.data.channel.secret }
    : { message: "Alert rule created." };
}

export async function revokeClient(fd: FormData): Promise<void> {
  await back("/api-access", await post(`/v1/api-clients/${segment(text(fd, "id"))}/revoke`, {}), "Client revoked.");
}

export async function createClient(_prev: SecretState, fd: FormData): Promise<SecretState> {
  const scopes = fd.getAll("scopes").filter((v): v is string => typeof v === "string");
  const r = await post<{ client_id: string; client_secret: string }>("/v1/api-clients", { name: text(fd, "name"), scopes });
  return r.ok ? { message: `Client ${r.data.client_id} created. Copy its secret now: it is not shown again.`, secret: r.data.client_secret } : { error: r.detail };
}

export async function openTicket(fd: FormData): Promise<void> {
  await back("/support", await post("/v1/support/tickets", { subject: text(fd, "subject"), text: text(fd, "text") }, key()), "Ticket opened.");
}

export async function addUser(fd: FormData): Promise<void> {
  await back(
    "/team",
    await post("/v1/team", { subject: text(fd, "subject"), email: text(fd, "email"), name: text(fd, "name"), role: text(fd, "role") }, key()),
    "User added. They sign in through your single sign-on.",
  );
}
