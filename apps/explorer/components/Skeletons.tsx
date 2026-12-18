// Skeletons that match the layout they stand in for: same boxes, same heights, so nothing moves when the data arrives.
// Decorative: each group says "Loading" once to a screen reader.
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

export function DashboardSkeleton() {
  return (
    <Group label="Loading the chain overview">
      <section className="ex-hero" aria-hidden="true">
        <div className="ex-hero__inner wrap">
          <div className="ex-hero__copy">
            <p className="t-eyebrow">Swanomaly explorer</p>
            <h1 className="t-headline ex-h1">Chain overview</h1>
            <div className="ex-tipcard">
              <div className="ex-tipcard__label">
                <span className="t-h3">Chain height</span>
                <span className="sk sk-line w-m" />
              </div>
              <span className="sk sk-fig" />
              <span className="sk sk-line w-xl" />
              <span className="sk sk-line w-l" />
            </div>
            <div className="ex-actions-row">
              <span className="sk sk-btn" />
              <span className="sk sk-btn sk-btn--s" />
            </div>
          </div>
          <div className="ex-hero__stage">
            <div className="ex-scene">
              <div className="ex-scene__frame">
                <span className="sk sk-disc" />
              </div>
            </div>
          </div>
        </div>
        <div className="ex-figures wrap">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="swn-stat sk-stat">
              <span className="sk sk-line w-m" />
              <span className="sk sk-num" />
              <span className="sk sk-line w-s" />
            </div>
          ))}
        </div>
      </section>
      <div className="ex-main ex-stack" aria-hidden="true">
        <div className="ex-split">
          <div className="card ex-card-stream">
            <span className="sk sk-line w-m sk-gap" />
            <Rows n={9} cols={5} />
          </div>
          <div className="card ex-card-activity">
            <span className="sk sk-line w-m sk-gap" />
            {Array.from({ length: 8 }, (_, i) => (
              <div key={i} className="sk-act">
                <span className="sk sk-line w-m" />
                <span className="sk sk-line w-l" />
              </div>
            ))}
          </div>
        </div>
      </div>
    </Group>
  );
}

export function BlockSkeleton() {
  return (
    <Group label="Loading the block">
      <div className="ex-main ex-stack" aria-hidden="true">
        <span className="sk sk-line w-m" />
        <div className="ex-blockhead">
          <span className="sk sk-seal" />
          <div className="ex-blockhead__text">
            <span className="sk sk-h1" />
            <span className="sk sk-line w-xl" />
            <span className="sk sk-line w-l" />
          </div>
        </div>
        <div className="ex-figures ex-figures--page">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="swn-stat sk-stat">
              <span className="sk sk-line w-m" />
              <span className="sk sk-num" />
            </div>
          ))}
        </div>
        <div className="card sk-proof">
          <span className="sk sk-line w-m" />
          <div className="ex-proof__grid">
            <div className="sk-col">
              {Array.from({ length: 5 }, (_, i) => (
                <span key={i} className="sk sk-line w-xl" />
              ))}
            </div>
            <div className="sk-col">
              {Array.from({ length: 6 }, (_, i) => (
                <span key={i} className="sk sk-step" />
              ))}
            </div>
          </div>
        </div>
      </div>
    </Group>
  );
}

export function AddressSkeleton() {
  return (
    <Group label="Loading the address">
      <div className="ex-main ex-stack" aria-hidden="true">
        <span className="sk sk-line w-m" />
        <span className="sk sk-h1" />
        <span className="sk sk-line w-xl" />
        <div className="ex-figures ex-figures--page">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="swn-stat sk-stat">
              <span className="sk sk-line w-m" />
              <span className="sk sk-num" />
            </div>
          ))}
        </div>
        <Rows n={6} cols={6} />
      </div>
    </Group>
  );
}

export function DetailSkeleton({ label = "Loading" }: { label?: string }) {
  return (
    <Group label={label}>
      <div className="ex-main ex-stack" aria-hidden="true">
        <span className="sk sk-line w-m" />
        <span className="sk sk-h1" />
        <div className="card sk-col">
          {Array.from({ length: 7 }, (_, i) => (
            <span key={i} className="sk sk-line w-xl" />
          ))}
        </div>
      </div>
    </Group>
  );
}

export function ListSkeleton({ label = "Loading", rows = 12, cols = 6 }: { label?: string; rows?: number; cols?: number }) {
  return (
    <Group label={label}>
      <div className="ex-main ex-stack" aria-hidden="true">
        <span className="sk sk-line w-m" />
        <span className="sk sk-h1" />
        <Rows n={rows} cols={cols} />
      </div>
    </Group>
  );
}

export function ChartsSkeleton({ label = "Loading" }: { label?: string }) {
  return (
    <Group label={label}>
      <div className="ex-main ex-stack" aria-hidden="true">
        <span className="sk sk-line w-m" />
        <span className="sk sk-h1" />
        <div className="ex-figures ex-figures--page">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="swn-stat sk-stat">
              <span className="sk sk-line w-m" />
              <span className="sk sk-num" />
            </div>
          ))}
        </div>
        <div className="ex-charts">
          {[0, 1, 2].map((i) => (
            <div key={i} className="card">
              <span className="sk sk-line w-m sk-gap" />
              <span className="sk sk-chart" />
            </div>
          ))}
        </div>
      </div>
    </Group>
  );
}
