// A server-rendered table with the look of the component library's Table (same classes, so the two cannot drift apart):
// for lists that need no sorting or selection and no script. Numbers are right-aligned, the scroll area is focusable.
import type { ReactNode } from "react";

export interface Col<T> {
  id: string;
  header: string;
  cell: (row: T) => ReactNode;
  /** Numbers, amounts and times: right-aligned with tabular figures. */
  numeric?: boolean;
  /** Let long text wrap instead of staying on one line. */
  wrap?: boolean;
}

export function DataTable<T>({
  caption,
  hideCaption = true,
  columns,
  rows,
  getKey,
  density = "comfortable",
  empty,
}: {
  caption: string;
  hideCaption?: boolean;
  columns: readonly Col<T>[];
  rows: readonly T[];
  getKey: (row: T) => string;
  density?: "comfortable" | "compact";
  empty?: ReactNode;
}) {
  return (
    <div className="swn-table" data-density={density}>
      <div className="swn-table__scroll" tabIndex={0} role="region" aria-label={`${caption}, scrollable`}>
        <table className="swn-table__table">
          <caption className={hideCaption ? "swn-sr" : "swn-table__caption"}>{caption}</caption>
          <thead>
            <tr>
              {columns.map((c) => (
                <th key={c.id} scope="col" data-numeric={c.numeric || undefined}>
                  {c.header}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={getKey(row)}>
                {columns.map((c) => (
                  <td key={c.id} data-numeric={c.numeric || undefined} className={c.wrap ? "is-wrap" : undefined}>
                    {c.cell(row)}
                  </td>
                ))}
              </tr>
            ))}
            {rows.length === 0 ? (
              <tr>
                <td colSpan={columns.length} className="swn-table__empty">
                  {empty ?? "No rows"}
                </td>
              </tr>
            ) : null}
          </tbody>
        </table>
      </div>
    </div>
  );
}
