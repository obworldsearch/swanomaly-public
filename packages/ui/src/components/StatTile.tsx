import { useId, type HTMLAttributes, type ReactNode } from "react";
import { Skeleton } from "./feedback.tsx";
import { Icon } from "./icons.tsx";
import { sparkline } from "./sparkline.ts";
import { cx } from "./util.ts";


export interface Delta {
  /** Already formatted, with its sign: "+2.4%". */
  value: string;
  direction: "up" | "down" | "flat";
  /** Whether the change is good, bad or just a change. The arrow and the sign carry the direction too. */
  tone?: "positive" | "negative" | "neutral";
  /** What it is compared with: "vs previous 24 h". */
  label?: string;
}

export interface StatTileProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  label: string;
  /** The headline figure, already formatted. `null` is shown as unknown, never as 0. */
  value: ReactNode | null;
  /** Lighter text after the figure, for example "blocks". */
  unit?: string;
  delta?: Delta;
  /** A short series for the trend line. */
  trend?: readonly number[];
  /** Text alternative of the trend line: "Hashrate, last 24 hours". */
  trendLabel?: string;
  /** Figure size: "xl" is the fluid `data-xl` role, "lg" the smaller `data` role for dense dashboards. */
  size?: "xl" | "lg";
  /** Small element at the end of the label row, for example a LiveIndicator. */
  aside?: ReactNode;
  loading?: boolean;
}

const W = 120;
const H = 32;

export function Sparkline({ values, label, live }: { values: readonly number[]; label: string; live?: boolean }) {
  const g = sparkline(values, W, H, 3);
  if (!g.path) return null;
  return (
    <svg className="swn-spark" data-live={live || undefined} viewBox={`0 0 ${W} ${H}`} width={W} height={H} role="img" aria-label={`${label}: from ${values[0]} to ${values[values.length - 1]}`}>
      <path d={g.path} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
      {g.last ? <circle cx={g.last.x} cy={g.last.y} r="2.5" className="swn-spark__end" /> : null}
    </svg>
  );
}

export function StatTile({ label, value, unit, delta, trend, trendLabel, aside, size = "xl", loading = false, className, ...rest }: StatTileProps) {
  const id = useId();
  const unknown = value === null || value === undefined;
  return (
    <div {...rest} className={cx("swn-stat", className)} data-size={size} role="group" aria-labelledby={`${id}-l`} aria-busy={loading || undefined}>
      <div className="swn-stat__head">
        <p className="swn-stat__label" id={`${id}-l`}>{label}</p>
        {aside ? <div className="swn-stat__aside">{aside}</div> : null}
      </div>
      {loading ? (
        <>
          <Skeleton width="7.5rem" height="2.5rem" shape="block" className="swn-stat__sk" />
          <span className="swn-sr">Loading</span>
        </>
      ) : (
        <p className="swn-stat__value" data-unknown={unknown || undefined}>
          {unknown ? (
            <>
              <span aria-hidden="true">{"\u2014"}</span>
              <span className="swn-sr">Unknown</span>
            </>
          ) : (
            <>
              <span className="swn-stat__figure">{value}</span>
              {unit ? <span className="swn-stat__unit">{unit}</span> : null}
            </>
          )}
        </p>
      )}
      {(delta || (trend && trend.length > 1)) && !loading ? (
        <div className="swn-stat__foot">
          {delta ? (
            <p className="swn-stat__delta" data-tone={delta.tone ?? "neutral"}>
              <Icon name={delta.direction === "up" ? "arrow-up" : delta.direction === "down" ? "arrow-down" : "minus"} size={16} />
              <span className="swn-stat__delta-value">{delta.value}</span>
              {delta.label ? <span className="swn-stat__delta-label">{delta.label}</span> : null}
            </p>
          ) : <span />}
          {trend && trend.length > 1 ? <Sparkline values={trend} label={trendLabel ?? `${label} trend`} /> : null}
        </div>
      ) : null}
    </div>
  );
}
