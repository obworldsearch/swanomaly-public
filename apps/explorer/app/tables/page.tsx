// Tables (§17.2): the Table Registry, public fields only (§7.2). Each table carries its family colour and its label.
import type { Metadata } from "next";
import Link from "next/link";

import { Badge, ErrorState, EmptyState } from "@swanomaly/ui/components";

import { Crumbs } from "@/components/Crumbs";
import { DataTable, type Col } from "@/components/DataTable";
import { api } from "@/lib/api";
import { famClass } from "@/lib/activity";
import { figure } from "@/lib/format";
import { FAMILY_NAMES } from "@swanomaly/ui";
import type { Table } from "@swanomaly/sdk";

export const metadata: Metadata = { title: "Tables" };
export const dynamic = "force-dynamic";

const COLUMNS: Col<Table>[] = [
  {
    id: "code",
    header: "Table",
    cell: (t) => (
      <Link href={`/tables/${t.code}`} className={`fchip ${famClass(t.table_id)}`}>
        <code>{t.code}</code>
      </Link>
    ),
  },
  { id: "name", header: "Name", wrap: true, cell: (t) => t.name },
  { id: "family", header: "Family", cell: (t) => FAMILY_NAMES[t.family] ?? t.family },
  { id: "version", header: "Version", numeric: true, cell: (t) => t.version },
  { id: "status", header: "Status", cell: (t) => <Badge tone={t.status === "active" ? "success" : "neutral"} dot>{t.status}</Badge> },
  { id: "weight", header: "Weight", numeric: true, cell: (t) => figure(t.weight + t.sponsored_weight) },
  { id: "cost", header: "Cost class", cell: (t) => t.cost_class },
];

export default async function Tables() {
  const tables = await api().tables().catch(() => null);
  return (
    <div className="ex-main ex-stack">
      <div>
        <Crumbs items={[{ label: "Overview", href: "/" }, { label: "Tables" }]} />
        <header className="ex-pagehead">
          <div>
            <h1 className="t-headline">Tables{tables ? ` (${figure(tables.length)})` : ""}</h1>
            <p className="t-lead">The science tables miners explore. Each block is won on one table, and every table carries the colour of its family.</p>
          </div>
        </header>
      </div>
      {tables === null ? (
        <ErrorState title="The registry did not load" headingLevel={2}>
          The explorer could not reach the public API. Reload the page to try again.
        </ErrorState>
      ) : tables.length === 0 ? (
        <EmptyState title="The registry is empty" icon="layers" headingLevel={2}>
          Tables appear here once the chain lists them.
        </EmptyState>
      ) : (
        <DataTable caption="Table registry" columns={COLUMNS} rows={tables} getKey={(t) => `${t.table_id}-${t.version}`} density="compact" />
      )}
    </div>
  );
}
