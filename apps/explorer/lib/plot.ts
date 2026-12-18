// Geometry of the explorer's charts (components/Chart.tsx), kept apart from the drawing so it can be tested. One scale for
// a series; counts start at zero; a flat series is drawn in the middle instead of dividing by zero.
export interface Point {
  x: number;
  y: number;
}

export const W = 600;
export const H = 160;
const TOP = 10;
const BOTTOM = 2;

export interface Scale {
  x: (v: number) => number;
  y: (v: number) => number;
  xMin: number;
  xMax: number;
  yMin: number;
  yMax: number;
}

export function scaleOf(points: readonly Point[], fromZero: boolean): Scale | null {
  if (points.length === 0) return null;
  const xs = points.map((p) => p.x);
  const ys = points.map((p) => p.y);
  const xMin = Math.min(...xs);
  const xMax = Math.max(...xs);
  const yMin = fromZero ? Math.min(0, ...ys) : Math.min(...ys);
  const yMax = Math.max(...ys);
  const xSpan = xMax - xMin;
  const ySpan = yMax - yMin;
  return {
    x: (v) => (xSpan === 0 ? W / 2 : ((v - xMin) / xSpan) * W),
    y: (v) => (ySpan === 0 ? (fromZero && yMax === 0 ? H - BOTTOM : H / 2) : H - BOTTOM - ((v - yMin) / ySpan) * (H - BOTTOM - TOP)),
    xMin,
    xMax,
    yMin,
    yMax,
  };
}

const r = (n: number) => Math.round(n * 100) / 100;

/** A line (straight segments) or a step line (a count that changes on a day). */
export function linePath(points: readonly Point[], s: Scale, step: boolean): string {
  return points
    .map((p, i) => {
      const x = r(s.x(p.x));
      const y = r(s.y(p.y));
      return i === 0 ? `M${x} ${y}` : step ? `H${x}V${y}` : `L${x} ${y}`;
    })
    .join("");
}

/** The same line closed down to the floor, for the soft area under it. */
export function areaPath(points: readonly Point[], s: Scale, step: boolean): string {
  if (points.length === 0) return "";
  const first = r(s.x(points[0]!.x));
  const last = r(s.x(points[points.length - 1]!.x));
  return `${linePath(points, s, step)}L${last} ${H}L${first} ${H}Z`;
}

/** Bars: one per point, with a gap, as [x, width] pairs. */
export function bars(points: readonly Point[], s: Scale): { x: number; y: number; w: number; h: number }[] {
  const slot = W / Math.max(1, points.length);
  return points.map((p, i) => {
    const y = r(s.y(p.y));
    return { x: r(i * slot + slot * 0.14), y, w: r(Math.max(0.6, slot * 0.72)), h: r(Math.max(1, H - y)) };
  });
}

/** Hover zones: one per point, meeting half way between neighbours (line charts) or slot by slot (bars). */
export function zones(points: readonly Point[], s: Scale, slotted: boolean): { x: number; width: number; at: number; point: Point }[] {
  if (slotted) {
    const slot = W / Math.max(1, points.length);
    return points.map((point, i) => ({ x: r(i * slot), width: r(slot), at: r((i + 0.5) * slot), point }));
  }
  return points.map((point, i) => {
    const here = s.x(point.x);
    const before = points[i - 1];
    const after = points[i + 1];
    const left = before ? (s.x(before.x) + here) / 2 : 0;
    const right = after ? (s.x(after.x) + here) / 2 : W;
    return { x: r(left), width: r(Math.max(0, right - left)), at: r(here), point };
  });
}

/** All the bars of a series as ONE path (a few kilobytes at most): a drawing made of hundreds of elements would be cut into
 *  streamed pieces by the renderer, which then wrap themselves in an inline style that the page's CSP refuses. */
export function barsPath(points: readonly Point[], s: Scale): string {
  return bars(points, s)
    .map((b) => `M${b.x} ${b.y}h${b.w}v${r(b.h)}h${r(-b.w)}Z`)
    .join("");
}

/** Where each point sits across the plot, in percent, for the pointer probe (the same positions as the hover zones). */
export function probeAt(points: readonly Point[], s: Scale, slotted: boolean): number[] {
  return zones(points, s, slotted).map((z) => r((z.at / W) * 100));
}
