// Geometry of the time and value plots (Plot.tsx), kept apart from the drawing so it can be tested.

export interface Point {
  x: number;
  y: number;
}

export const PLOT_WIDTH = 600;
export const PLOT_HEIGHT = 160;
/** Room kept above the highest value, so a line never runs along the edge. */
const HEADROOM = 8;

export interface Scale {
  x: (v: number) => number;
  y: (v: number) => number;
  xMin: number;
  xMax: number;
  yMin: number;
  yMax: number;
}

/** One scale for every series of a plot: there is only one axis. Counts start at zero. */
export function scale(series: readonly (readonly Point[])[], fromZero: boolean): Scale | null {
  const all = series.flat();
  if (all.length === 0) return null;
  const xs = all.map((p) => p.x);
  const ys = all.map((p) => p.y);
  const xMin = Math.min(...xs);
  const xMax = Math.max(...xs);
  const yMin = fromZero ? Math.min(0, ...ys) : Math.min(...ys);
  const yMax = Math.max(...ys);
  const xSpan = xMax - xMin || 1;
  const ySpan = yMax - yMin || 1;
  return {
    // A single instant sits in the middle.
    x: (v) => (xMax === xMin ? PLOT_WIDTH / 2 : ((v - xMin) / xSpan) * PLOT_WIDTH),
    y: (v) => PLOT_HEIGHT - 1 - ((v - yMin) / ySpan) * (PLOT_HEIGHT - 1 - HEADROOM),
    xMin,
    xMax,
    yMin,
    yMax,
  };
}

const at = (n: number) => Math.round(n * 100) / 100;

/** The path of a series: straight segments, or steps for a count that only changes on a day. */
export function path(points: readonly Point[], s: Scale, step: boolean): string {
  return points
    .map((p, i) => {
      const x = at(s.x(p.x));
      const y = at(s.y(p.y));
      if (i === 0) return `M${x} ${y}`;
      return step ? `H${x}V${y}` : `L${x} ${y}`;
    })
    .join("");
}

/** The hover zones: one per point, meeting half way between neighbours. */
export function zones(points: readonly Point[], s: Scale): { x: number; width: number; at: number; point: Point }[] {
  return points.map((point, i) => {
    const here = s.x(point.x);
    const before = points[i - 1];
    const after = points[i + 1];
    const left = before ? (s.x(before.x) + here) / 2 : 0;
    const right = after ? (s.x(after.x) + here) / 2 : PLOT_WIDTH;
    return { x: at(left), width: at(Math.max(0, right - left)), at: at(here), point };
  });
}
