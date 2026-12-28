"use client";
// A table that shows a page of its rows at a time. Without a script the first page is there. A row opens its page: its first cell holds
// the link, stretched over the row by the style.
import { type ReactNode, useEffect, useState } from "react";

import { count } from "@/lib/view";

export interface PagedCol<T> {
  id: string;
  head: string;
  cell: (row: T) => ReactNode;
  num?: boolean;
  /** Left out on a phone. */
  wide?: boolean;
  wrap?: boolean;
}

export function Paged<T>({ caption, cols, rows, keyOf, per = 20, empty = "Nothing matches." }: { caption: string; cols: readonly PagedCol<T>[]; rows: readonly T[]; keyOf: (r: T) => string; per?: number; empty?: ReactNode }) {
  const [page, setPage] = useState(0);
  const pages = Math.max(1, Math.ceil(rows.length / per));
  const at = Math.min(page, pages - 1);
  useEffect(() => setPage(0), [rows.length]);
  const cls = (c: PagedCol<T>) => [c.num && "is-num", c.wide && "v-hide-s", c.wrap && "is-wrap"].filter(Boolean).join(" ") || undefined;
  if (rows.length === 0) return <p className="v-dim">{empty}</p>;
  const from = at * per;
  return (
    <>
      <div className="v-tbl" tabIndex={0} role="region" aria-label={caption}>
        <table>
          <caption className="sr-only">{caption}</caption>
          <thead>
            <tr>
              {cols.map((c) => (
                <th key={c.id} scope="col" className={cls(c)}>
                  {c.head}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.slice(from, from + per).map((r) => (
              <tr key={keyOf(r)}>
                {cols.map((c) => (
                  <td key={c.id} className={cls(c)}>
                    {c.cell(r)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {pages > 1 ? (
        <div className="v-pager">
          <span aria-live="polite">
            {count(from + 1)} to {count(Math.min(rows.length, from + per))} of {count(rows.length)}
          </span>
          <div>
            <button type="button" disabled={at === 0} onClick={() => setPage(at - 1)}>
              Previous
            </button>
            <button type="button" disabled={at === pages - 1} onClick={() => setPage(at + 1)}>
              Next
            </button>
          </div>
        </div>
      ) : null}
    </>
  );
}

/** Rows made on the server, paged in the browser. */
export function PagedRows({ caption, heads, rows, per, empty }: { caption: string; heads: readonly { head: string; num?: boolean; wide?: boolean; wrap?: boolean }[]; rows: readonly { key: string; cells: readonly ReactNode[] }[]; per?: number; empty?: ReactNode }) {
  return <Paged caption={caption} per={per ?? 20} empty={empty} rows={rows} keyOf={(r) => r.key} cols={heads.map((h, i) => ({ id: String(i), ...h, cell: (r: { cells: readonly ReactNode[] }) => r.cells[i] }))} />;
}
