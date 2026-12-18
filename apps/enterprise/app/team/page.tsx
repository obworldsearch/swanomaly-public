// Team (§17.5): users and roles (Owner, Admin, Analyst, Viewer, Billing), SSO and SCIM provisioning.
import type { Metadata } from "next";

import { addUser } from "@/app/actions";
import { Ledger, Notice, Problem, Section, Title } from "@/components/ui";
import { get } from "@/lib/api";
import { date } from "@/lib/format";

export const metadata: Metadata = { title: "Team" };
export const dynamic = "force-dynamic";

type User = { id: string; subject: string; email: string; name: string; role: string; active: boolean; created: number };

export default async function TeamPage({ searchParams }: { searchParams: Promise<{ done?: string; error?: string }> }) {
  const q = await searchParams;
  const users = await get<User[]>("/v1/team");
  return (
    <>
      <Title intro="People sign in through your organisation's single sign-on with multi-factor authentication. Your identity provider can provision users with SCIM 2.0 at /scim/v2/Users using an API client with the scim scope.">
        Team
      </Title>
      <Notice done={q.done} error={q.error} />
      {users.ok ? (
        <Ledger head={["Name", "Email", "Role", "Status", "Added"]} rows={users.data.map((u) => [u.name, u.email, u.role, u.active ? "Active" : "Deactivated", date(u.created)])} empty="No users." />
      ) : (
        <Problem status={users.status} detail={users.detail} />
      )}
      <Section title="Add a user">
        <form action={addUser} className="grid max-w-[80ch] gap-12 md:grid-cols-2">
          <label className="field">
            <span>Identity-provider subject</span>
            <input name="subject" required />
          </label>
          <label className="field">
            <span>Email</span>
            <input name="email" type="email" required />
          </label>
          <label className="field">
            <span>Name</span>
            <input name="name" required />
          </label>
          <label className="field">
            <span>Role</span>
            <select name="role" defaultValue="viewer">
              <option value="admin">Admin</option>
              <option value="analyst">Analyst</option>
              <option value="viewer">Viewer</option>
              <option value="billing">Billing</option>
              <option value="owner">Owner</option>
            </select>
          </label>
          <button type="submit" className="button self-start">
            Add
          </button>
        </form>
      </Section>
    </>
  );
}
