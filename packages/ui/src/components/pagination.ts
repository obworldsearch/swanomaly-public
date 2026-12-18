// Page list of the Pagination: first, last and the current page with its siblings, gaps as "gap".
// The number of slots is constant, so the control does not change width while paging.

export type PageItem = number | "gap";

export function pageRange(page: number, pageCount: number, siblings: number = 1): PageItem[] {
  const count = Math.max(0, Math.floor(pageCount));
  const slots = siblings * 2 + 5;
  if (count <= slots) return Array.from({ length: count }, (_, i) => i + 1);
  const current = Math.min(Math.max(1, Math.floor(page)), count);
  const edge = siblings * 2 + 3;
  const range = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => from + i);
  if (current < edge) return [...range(1, edge), "gap", count];
  if (current > count - edge + 1) return [1, "gap", ...range(count - edge + 1, count)];
  return [1, "gap", ...range(current - siblings, current + siblings), "gap", count];
}

/** 1-based inclusive item range of a page, for "Showing 21 to 40 of 1,204". */
export function pageSummary(page: number, pageSize: number, total: number): { from: number; to: number; total: number } {
  if (total <= 0) return { from: 0, to: 0, total: 0 };
  const from = (page - 1) * pageSize + 1;
  return { from, to: Math.min(total, page * pageSize), total };
}
