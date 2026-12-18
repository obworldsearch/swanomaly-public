// A server-rendered plot: one series, optionally beside a reference series drawn as context. No
// script and no inline style, so it passes the nonce CSP; hovering a point shows its value, and the
// same values are in a table underneath.
import { PLOT_HEIGHT, PLOT_WIDTH, type Point, path, scale, zones } from "./plot.ts";

export interface PlotSeries {
  name: string;
  points: readonly Point[];
}

export function Plot({
  label,
  series,
  reference,
  xName,
  yName,
  formatX,
  formatY,
  counts = false,
}: {
  /** What the plot shows, for screen readers. */
  label: string;
  series: PlotSeries;
  reference?: PlotSeries | undefined;
  xName: string;
  yName: string;
  formatX: (x: number) => string;
  formatY: (y: number) => string;
  /** A running count: drawn in steps, from zero. */
  counts?: boolean;
}) {
  const s = scale(reference ? [series.points, reference.points] : [series.points], counts);
  if (!s) return <p className="text-12 text-text-secondary">No point to draw yet.</p>;
  return (
    <figure className="flex min-w-0 flex-col gap-4">
      {reference ? (
        <ul className="flex flex-wrap gap-x-16 text-12 text-text-secondary" aria-label="Legend">
          <li className="flex items-center gap-8">
            <span aria-hidden="true" className="inline-block h-[2px] w-[16px] bg-accent" />
            {series.name}
          </li>
          <li className="flex items-center gap-8">
            <span aria-hidden="true" className="inline-block h-[2px] w-[16px] bg-text-secondary" />
            {reference.name}
          </li>
        </ul>
      ) : null}
      <div className="flex justify-between gap-8 text-12 text-text-secondary">
        <span>{yName}</span>
        <span className="tabular">{formatY(s.yMax)}</span>
      </div>
      <svg
        viewBox={`0 0 ${PLOT_WIDTH} ${PLOT_HEIGHT}`}
        preserveAspectRatio="none"
        role="img"
        aria-label={label}
        className="h-[140px] w-full"
      >
        <line x1="0" x2={PLOT_WIDTH} y1={PLOT_HEIGHT - 0.5} y2={PLOT_HEIGHT - 0.5} className="stroke-hairline" strokeWidth="1" />
        {reference ? (
          <path d={path(reference.points, s, counts)} fill="none" strokeWidth="2" vectorEffect="non-scaling-stroke" className="stroke-text-secondary" />
        ) : null}
        <path d={path(series.points, s, counts)} fill="none" strokeWidth="2" vectorEffect="non-scaling-stroke" className="stroke-accent" />
        {zones(series.points, s).map((z) => (
          <g key={z.point.x} className="group">
            <title>{`${formatX(z.point.x)}: ${formatY(z.point.y)}`}</title>
            <rect x={z.x} y="0" width={z.width} height={PLOT_HEIGHT} fill="transparent" />
            <line x1={z.at} x2={z.at} y1="0" y2={PLOT_HEIGHT} strokeWidth="1" vectorEffect="non-scaling-stroke" className="stroke-text-secondary opacity-0 group-hover:opacity-100" />
          </g>
        ))}
      </svg>
      <div className="flex justify-between gap-8 text-12 text-text-secondary">
        <span className="tabular">{formatX(s.xMin)}</span>
        <span>{xName}</span>
        <span className="tabular">{formatX(s.xMax)}</span>
      </div>
      <details className="text-12">
        <summary className="cursor-pointer text-text-secondary">Table of values</summary>
        <div className="max-h-[200px] overflow-auto" tabIndex={0} role="region" aria-label={`${label}: values`}>
          <table className="ledger w-full">
            <thead>
              <tr>
                <th scope="col">{xName}</th>
                <th scope="col">{series.name}</th>
              </tr>
            </thead>
            <tbody>
              {series.points.map((p) => (
                <tr key={p.x}>
                  <td>{formatX(p.x)}</td>
                  <td>{formatY(p.y)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {reference ? (
            <table className="ledger w-full">
              <thead>
                <tr>
                  <th scope="col">{xName}</th>
                  <th scope="col">{reference.name}</th>
                </tr>
              </thead>
              <tbody>
                {reference.points.map((p) => (
                  <tr key={p.x}>
                    <td>{formatX(p.x)}</td>
                    <td>{formatY(p.y)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : null}
        </div>
      </details>
    </figure>
  );
}
