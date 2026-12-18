"use client";
// The transactions of an address, in the component library's Table: sortable by block and by amount, hashes copyable, the
// direction always in words as well as in colour. An amount the API does not give is unknown ("—"), never 0.
import Link from "next/link";

import { Amount, Badge, Hash, Table, type Column } from "@swanomaly/ui/components";

import { figure } from "@/lib/format";

export interface HistoryRow {
  id: string;
  height: number;
  kind: string;
  direction: "in" | "out";
  amount: number | null;
  /** The other side of the transfer, when there is one. */
  other: string | null;
}

const COLUMNS: Column<HistoryRow>[] = [
  { id: "tx", header: "Transaction", cell: (r) => <Hash value={r.id} kind="transaction" href={`/tx/${r.id}`} head={10} tail={6} /> },
  {
    id: "block",
    header: "Block",
    numeric: true,
    sortValue: (r) => r.height,
    cell: (r) => (
      <Link href={`/block/${r.height}`} className="ex-tlink">
        {figure(r.height)}
      </Link>
    ),
  },
  { id: "kind", header: "Kind", cell: (r) => <span className="ex-kind">{r.kind.replaceAll("_", " ")}</span> },
  {
    id: "direction",
    header: "Direction",
    cell: (r) => (
      <Badge tone="neutral" icon={r.direction === "in" ? "receive" : "send"}>
        {r.direction === "in" ? "In" : "Out"}
      </Badge>
    ),
  },
  { id: "other", header: "Counterparty", cell: (r) => (r.other ? <Hash value={r.other} kind="address" href={`/address/${r.other}`} head={10} tail={6} /> : <span className="t-muted">—</span>) },
  {
    id: "amount",
    header: "Amount",
    numeric: true,
    sortValue: (r) => (r.amount === null ? null : r.direction === "out" ? -r.amount : r.amount),
    cell: (r) => <Amount value={r.amount === null ? null : r.direction === "out" ? -r.amount : r.amount} delta />,
  },
];

export function AddressHistory({ rows }: { rows: HistoryRow[] }) {
  return <Table caption="Transactions of this address" hideCaption columns={COLUMNS} rows={rows} getRowId={(r) => r.id} defaultSort={{ columnId: "block", direction: "desc" }} density="compact" />;
}
