"use client";
// The transactions of a block, in the component library's Table.
import { Amount, Hash, Table, type Column } from "@swanomaly/ui/components";

export interface TxRow {
  id: string;
  kind: string;
  sender: string;
  amount: number | null;
  fee: number;
}

const COLUMNS: Column<TxRow>[] = [
  { id: "id", header: "Transaction", cell: (r) => <Hash value={r.id} kind="transaction" href={`/tx/${r.id}`} head={10} tail={6} /> },
  { id: "kind", header: "Kind", cell: (r) => <span className="ex-kind">{r.kind.replaceAll("_", " ")}</span> },
  { id: "from", header: "From", cell: (r) => <Hash value={r.sender} kind="address" href={`/address/${r.sender}`} head={10} tail={6} /> },
  { id: "amount", header: "Amount", numeric: true, sortValue: (r) => r.amount, cell: (r) => <Amount value={r.amount} /> },
  { id: "fee", header: "Fee", numeric: true, sortValue: (r) => r.fee, cell: (r) => <Amount value={r.fee} /> },
];

export function BlockTxs({ rows }: { rows: TxRow[] }) {
  return <Table caption="Transactions in this block" hideCaption columns={COLUMNS} rows={rows} getRowId={(r) => r.id} density="compact" />;
}
