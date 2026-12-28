// What a page shows while its data is read: the same frame as the page (a stage or a band, a row of figures, rows), so little moves
// when the data arrives. Decorative: each one says once to a screen reader what is loading.
import type { ReactNode } from "react";

function Group({ children, label = "Loading" }: { children: ReactNode; label?: string }) {
  return (
    <div role="status" aria-busy="true" className="sk-group">
      <span className="sr-only">{label}</span>
      {children}
    </div>
  );
}

const Rows = ({ n, cols = 5 }: { n: number; cols?: number }) => (
  <div className="swn-table sk-table" aria-hidden="true">
    <div className="sk-table__head">
      {Array.from({ length: cols }, (_, i) => (
        <span key={i} className="sk sk-line w-s" />
      ))}
    </div>
    {Array.from({ length: n }, (_, i) => (
      <div key={i} className="sk-row">
        {Array.from({ length: cols }, (_, j) => (
          <span key={j} className={j === 0 ? "sk sk-line w-m" : "sk sk-line w-s"} />
        ))}
      </div>
    ))}
  </div>
);

/** Only the table of a list, for the Suspense of a page whose heading is already there. */
export function RowsSkeleton({ rows = 12, cols = 6, label = "Loading" }: { rows?: number; cols?: number; label?: string }) {
  return (
    <Group label={label}>
      <Rows n={rows} cols={cols} />
    </Group>
  );
}

/** A whole page. The sky of the stage stays in place behind it, so going from one page to another never flashes. */
export function PageSkeleton({ label, size = "full", figures = 5, rows = 8, cols = 5 }: { label: string; size?: "full" | "short" | "band"; figures?: number; rows?: number; cols?: number }) {
  return (
    <Group label={label}>
      <div className={`stage is-${size}`} data-theme="ink" aria-hidden="true">
        <div className="stage__in">
          <span className="sk sk-h1" />
          <span className="sk sk-line w-xl" />
          <span className="sk sk-line w-l" />
        </div>
      </div>
      <div className="v-sec is-tight" aria-hidden="true">
        {figures > 0 ? (
          <div className="v-strip">
            {Array.from({ length: figures }, (_, i) => (
              <div key={i} className="v-stat">
                <span className="sk sk-num" />
                <span className="sk sk-line w-m" />
              </div>
            ))}
          </div>
        ) : null}
        <div className="v-gap">
          <Rows n={rows} cols={cols} />
        </div>
      </div>
    </Group>
  );
}
