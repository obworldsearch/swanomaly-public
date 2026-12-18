"use client";
import { useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Skeleton } from "./feedback.tsx";
import { Icon } from "./icons.tsx";
import { ariaSort, nextSort, sortRows, type SortState, type SortValue } from "./table.ts";
import { cx } from "./util.ts";

export interface Column<T> {
  id: string;
  header: string;
  cell: (row: T) => ReactNode;
  /** Numbers, amounts and times: right-aligned with tabular figures, header aligned the same way. */
  numeric?: boolean;
  /** Value used for sorting; a column without it is not sortable. */
  sortValue?: (row: T) => SortValue;
  /** CSS width, for example "8rem". */
  width?: string;
  /** Hides the header text visually (it stays for assistive technology). */
  hideHeader?: boolean;
}

export interface TableProps<T> {
  /** Names the table; shown above it unless `hideCaption`. */
  caption: string;
  hideCaption?: boolean;
  columns: readonly Column<T>[];
  rows: readonly T[];
  getRowId: (row: T) => string;
  density?: "comfortable" | "compact";
  /** Scroll area height; the header sticks to its top. */
  maxHeight?: string;
  /** Controlled sort. Leave undefined for an uncontrolled table. */
  sort?: SortState;
  defaultSort?: SortState;
  onSortChange?: (sort: SortState) => void;
  /** Rows are already sorted by the server: the table only shows the state. */
  manualSort?: boolean;
  selectedId?: string | null;
  /** Makes rows keyboard-focusable and selectable (Enter or Space). */
  onRowSelect?: (row: T) => void;
  /** Freezes the hover state on one row, for documentation and visual tests. */
  forceHoverId?: string;
  loading?: boolean;
  loadingRows?: number;
  /** Shown instead of the rows when there are none. */
  empty?: ReactNode;
  className?: string;
}

export function Table<T>({
  caption,
  hideCaption,
  columns,
  rows,
  getRowId,
  density = "comfortable",
  maxHeight,
  sort,
  defaultSort = null,
  onSortChange,
  manualSort = false,
  selectedId,
  onRowSelect,
  forceHoverId,
  loading = false,
  loadingRows = 5,
  empty,
  className,
}: TableProps<T>) {
  const [innerSort, setInnerSort] = useState<SortState>(defaultSort);
  const current = sort !== undefined ? sort : innerSort;
  const shown = useMemo(() => {
    if (manualSort || !current) return rows;
    const col = columns.find((c) => c.id === current.columnId);
    return col?.sortValue ? sortRows(rows, current, (r) => col.sortValue!(r)) : rows;
  }, [rows, columns, current, manualSort]);
  const selectable = Boolean(onRowSelect);
  const [active, setActive] = useState<string | null>(null);
  const body = useRef<HTMLTableSectionElement>(null);
  const tabStop = active && shown.some((r) => getRowId(r) === active) ? active : selectedId ?? (shown[0] ? getRowId(shown[0]) : null);

  const onSort = (id: string) => {
    const next = nextSort(current, id);
    setInnerSort(next);
    onSortChange?.(next);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTableSectionElement>) => {
    if (!selectable) return;
    const rowsEls = Array.from(body.current?.querySelectorAll<HTMLElement>("tr[data-row]") ?? []);
    const at = rowsEls.indexOf(document.activeElement as HTMLElement);
    const to = e.key === "ArrowDown" ? at + 1 : e.key === "ArrowUp" ? at - 1 : e.key === "Home" ? 0 : e.key === "End" ? rowsEls.length - 1 : -1;
    const el = rowsEls[to];
    if (at < 0 || !el) return;
    e.preventDefault();
    el.focus();
  };

  return (
    <div className={cx("swn-table", className)} data-density={density}>
      <div className="swn-table__scroll" style={maxHeight ? { maxBlockSize: maxHeight } : undefined} tabIndex={0} role="region" aria-label={`${caption}, scrollable`}>
        <table className="swn-table__table">
          <caption className={hideCaption ? "swn-sr" : "swn-table__caption"}>{caption}</caption>
          <colgroup>
            {columns.map((c) => (
              <col key={c.id} style={c.width ? { inlineSize: c.width } : undefined} />
            ))}
          </colgroup>
          <thead>
            <tr>
              {columns.map((c) => {
                const sortable = Boolean(c.sortValue);
                return (
                  <th key={c.id} scope="col" data-numeric={c.numeric || undefined} aria-sort={sortable ? ariaSort(current, c.id) : undefined}>
                    {sortable ? (
                      <button type="button" className="swn-th-sort" onClick={() => onSort(c.id)} data-sort-column={c.id}>
                        <span className={c.hideHeader ? "swn-sr" : undefined}>{c.header}</span>
                        <Icon name={current?.columnId === c.id ? (current.direction === "asc" ? "arrow-up" : "arrow-down") : "sort"} size={16} />
                      </button>
                    ) : (
                      <span className={c.hideHeader ? "swn-sr" : undefined}>{c.header}</span>
                    )}
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody ref={body} onKeyDown={onKeyDown}>
            {loading
              ? Array.from({ length: loadingRows }, (_, i) => (
                  <tr key={i} aria-hidden="true">
                    {columns.map((c, j) => (
                      <td key={c.id} data-numeric={c.numeric || undefined}>
                        <Skeleton width={c.numeric ? "4.5rem" : j === 0 ? "8rem" : "6rem"} />
                      </td>
                    ))}
                  </tr>
                ))
              : shown.map((row) => {
                  const id = getRowId(row);
                  const selected = selectedId === id;
                  return (
                    <tr
                      key={id}
                      data-row={id}
                      data-selected={selected || undefined}
                      data-force={forceHoverId === id ? "hover" : undefined}
                      aria-selected={selectable ? selected : undefined}
                      tabIndex={selectable ? (tabStop === id ? 0 : -1) : undefined}
                      onFocus={selectable ? () => setActive(id) : undefined}
                      onClick={selectable ? () => onRowSelect?.(row) : undefined}
                      onKeyDown={
                        selectable
                          ? (e) => {
                              if ((e.key === "Enter" || e.key === " ") && e.target === e.currentTarget) {
                                e.preventDefault();
                                onRowSelect?.(row);
                              }
                            }
                          : undefined
                      }
                    >
                      {columns.map((c) => {
                        const v = c.sortValue?.(row);
                        return (
                          <td key={c.id} data-numeric={c.numeric || undefined} data-sort-value={v === null || v === undefined ? undefined : String(v)}>
                            {c.cell(row)}
                          </td>
                        );
                      })}
                    </tr>
                  );
                })}
            {!loading && shown.length === 0 ? (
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
