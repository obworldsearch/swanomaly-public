// Sorting helpers of the Table. Pure: the component renders, these decide the order.

export type SortDirection = "asc" | "desc";
export type SortState = { columnId: string; direction: SortDirection } | null;
export type SortValue = string | number | bigint | boolean | Date | null | undefined;

/** Cycle on one column: ascending, descending, then back to the data's own order. */
export function nextSort(current: SortState, columnId: string): SortState {
  if (!current || current.columnId !== columnId) return { columnId, direction: "asc" };
  return current.direction === "asc" ? { columnId, direction: "desc" } : null;
}

export function ariaSort(current: SortState, columnId: string): "ascending" | "descending" | "none" {
  if (!current || current.columnId !== columnId) return "none";
  return current.direction === "asc" ? "ascending" : "descending";
}

const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });

/** Unknown values (null, undefined, NaN, invalid dates) are never ordered among real ones. */
export function isUnknown(v: SortValue): boolean {
  return v === null || v === undefined || (typeof v === "number" && Number.isNaN(v)) || (v instanceof Date && Number.isNaN(v.getTime()));
}

/** Ascending comparison of two known values. Numbers and bigints compare exactly with each other. */
export function compareValues(a: SortValue, b: SortValue): number {
  if (a instanceof Date) a = a.getTime();
  if (b instanceof Date) b = b.getTime();
  if (typeof a === "boolean") a = a ? 1 : 0;
  if (typeof b === "boolean") b = b ? 1 : 0;
  if (typeof a === "string" && typeof b === "string") return collator.compare(a, b);
  if ((typeof a === "number" || typeof a === "bigint") && (typeof b === "number" || typeof b === "bigint")) {
    return a < b ? -1 : a > b ? 1 : 0;
  }
  return collator.compare(String(a), String(b));
}

/** A new array in sort order. Stable; unknown values go last whatever the direction. */
export function sortRows<T>(rows: readonly T[], sort: SortState, getValue: (row: T, columnId: string) => SortValue): T[] {
  if (!sort) return [...rows];
  const sign = sort.direction === "asc" ? 1 : -1;
  return rows
    .map((row, index) => ({ row, index, value: getValue(row, sort.columnId) }))
    .sort((x, y) => {
      const ux = isUnknown(x.value);
      const uy = isUnknown(y.value);
      if (ux || uy) return ux === uy ? x.index - y.index : ux ? 1 : -1;
      return sign * compareValues(x.value, y.value) || x.index - y.index;
    })
    .map((e) => e.row);
}
