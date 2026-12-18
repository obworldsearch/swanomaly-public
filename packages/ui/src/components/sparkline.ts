// Geometry of the Sparkline of a stat tile (pure).

export interface SparklineGeometry {
  /** SVG path data; empty when there are fewer than two finite values. */
  path: string;
  /** The last point, for the end marker; null when there is no path. */
  last: { x: number; y: number } | null;
  min: number;
  max: number;
}

const r = (n: number) => Math.round(n * 100) / 100;

/** Maps values to a polyline inside `width` x `height`, `pad` pixels from every edge. A flat series is a
 * centred line. Non-finite values are skipped. */
export function sparkline(values: readonly number[], width: number, height: number, pad: number = 2): SparklineGeometry {
  const v = values.filter((n) => Number.isFinite(n));
  if (v.length < 2) return { path: "", last: null, min: v[0] ?? 0, max: v[0] ?? 0 };
  const min = Math.min(...v);
  const max = Math.max(...v);
  const span = max - min;
  const w = width - pad * 2;
  const h = height - pad * 2;
  const pts = v.map((n, i) => ({ x: r(pad + (w * i) / (v.length - 1)), y: r(span === 0 ? height / 2 : pad + h - ((n - min) / span) * h) }));
  return { path: pts.map((p, i) => `${i === 0 ? "M" : "L"}${p.x} ${p.y}`).join(" "), last: pts[pts.length - 1] ?? null, min, max };
}
