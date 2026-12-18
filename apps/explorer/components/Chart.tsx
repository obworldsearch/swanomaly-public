// A server-rendered chart (line, step line or bars) themed by the data tokens: no script and no inline style, so it
// passes the nonce CSP. Hovering a point shows its value (the SVG title), and the same values are in a table underneath, so
// the chart is never the only way to read the data. The ends of both axes are printed.
import { areaPath, barsPath, H, linePath, probeAt, scaleOf, W, type Point } from "@/lib/plot";

import { ChartProbe } from "./ChartProbe";

export function Chart({
  points,
  kind,
  tone = 1,
  label,
  xName,
  yName,
  formatX,
  formatY,
  fromZero = kind !== "line",
}: {
  points: readonly Point[];
  kind: "line" | "steps" | "bars";
  /** 1 to 6: the data-viz colour of the series. */
  tone?: 1 | 2 | 3 | 4 | 5 | 6;
  /** What the chart shows, for screen readers. */
  label: string;
  xName: string;
  yName: string;
  formatX: (x: number) => string;
  formatY: (y: number) => string;
  fromZero?: boolean;
}) {
  const s = scaleOf(points, fromZero);
  if (!s) return <p className="ex-unknown">No point to draw yet.</p>;
  const step = kind === "steps";
  const at = probeAt(points, s, kind === "bars");
  const text = points.map((p) => `${formatX(p.x)}: ${formatY(p.y)}`);
  return (
    <figure className="ex-chart" data-tone={tone}>
      <div className="ex-chart__axis">
        <span>{fromZero ? yName : `${yName} (scale starts at ${formatY(s.yMin)})`}</span>
        <span className="t-num">{formatY(s.yMax)}</span>
      </div>
      <div className="ex-chart__plot">
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={label} className="ex-chart__svg">
          <line x1="0" x2={W} y1={H * 0.25} y2={H * 0.25} className="ex-chart__grid" />
          <line x1="0" x2={W} y1={H * 0.5} y2={H * 0.5} className="ex-chart__grid" />
          <line x1="0" x2={W} y1={H * 0.75} y2={H * 0.75} className="ex-chart__grid" />
          <line x1="0" x2={W} y1={H - 0.5} y2={H - 0.5} className="ex-chart__floor" />
          {kind === "bars" ? (
            <path d={barsPath(points, s)} className="ex-chart__bar" />
          ) : (
            <>
              <path d={areaPath(points, s, step)} className="ex-chart__area" />
              <path d={linePath(points, s, step)} fill="none" vectorEffect="non-scaling-stroke" className="ex-chart__line" />
            </>
          )}
        </svg>
        <ChartProbe at={at} text={text} />
      </div>
      <div className="ex-chart__axis">
        <span className="t-num">{formatX(s.xMin)}</span>
        <span>{xName}</span>
        <span className="t-num">{formatX(s.xMax)}</span>
      </div>
      <details className="ex-more">
        <summary>Table of values</summary>
        <div className="ex-chart__values" tabIndex={0} role="region" aria-label={`${label}: values`}>
          <table>
            <thead>
              <tr>
                <th scope="col">{xName}</th>
                <th scope="col">{yName}</th>
              </tr>
            </thead>
            <tbody>
              {points.map((p) => (
                <tr key={p.x}>
                  <td>{formatX(p.x)}</td>
                  <td>{formatY(p.y)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </figure>
  );
}
