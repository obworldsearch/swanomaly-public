// The small pieces the pages are made of. They render on the server or in the browser and carry no style attribute.
import { Draw } from "@/components/Draw";
import Link from "next/link";
import type { ReactNode } from "react";

export const Stat = ({ value, label, unit }: { value: ReactNode; label: ReactNode; unit?: ReactNode }) => (
  <div className="v-stat">
    <span className="v-fig">
      {value}
      {unit ? <small> {unit}</small> : null}
    </span>
    <span>{label}</span>
  </div>
);

export const Strip = ({ label, children }: { label: string; children: ReactNode }) => (
  <section className="v-strip" aria-label={label}>
    {children}
  </section>
);

export type Fact = readonly [term: ReactNode, value: ReactNode, mono?: boolean];
/** Terms and values; a false or null entry is left out. */
export const Kv = ({ rows }: { rows: readonly (Fact | false | null | undefined)[] }) => (
  <dl className="v-kv">
    {rows.flatMap((r, i) =>
      r
        ? [
            <dt key={`t${i}`}>{r[0]}</dt>,
            <dd key={`d${i}`} className={r[2] ? "v-mono v-any" : undefined}>
              {r[1]}
            </dd>,
          ]
        : [],
    )}
  </dl>
);

/** A bar from 0 to 1. The figure is always written next to it, so it is hidden from screen readers. */
export const Meter = ({ part }: { part: number }) => (
  <Draw
    className="v-meter"
    box="0 0 100 6"
    shapes={[
      ["rect", { className: "t", width: 100, height: 6 }],
      ["rect", { className: "f", width: Math.max(0, Math.min(100, part * 100)).toFixed(2), height: 6 }],
    ]}
  />
);

export const More = ({ href, children }: { href: string; children: ReactNode }) => (
  <Link className="v-link" href={href}>
    {children} <span aria-hidden="true">→</span>
  </Link>
);

export function Head({ title, lede, id, children }: { title: ReactNode; lede?: ReactNode; id?: string; children?: ReactNode }) {
  return (
    <div className="v-hd">
      <div>
        <h2 className="v-h2" id={id}>
          {title}
        </h2>
        {lede ? <p className="v-lede">{lede}</p> : null}
      </div>
      {children}
    </div>
  );
}

/** Short paragraphs under small headings, two or three across. */
export function Points({ items, across = 2 }: { items: readonly (readonly [string, ReactNode])[]; across?: 2 | 3 }) {
  return (
    <div className="v-cols">
      {items.map(([h, p]) => (
        <div key={h} className={across === 3 ? "v-c4" : "v-c6"}>
          <h3 className="v-h3">{h}</h3>
          <p className="v-dim">{p}</p>
        </div>
      ))}
    </div>
  );
}

/** How the new coins of a block are divided (ADR 0140): drawn at their true width, always written. */
export const CoinSplit = () => (
  <div className="v-split">
    <div>
      <span className="v-fig">10 %</span>
      <span>Development Fund, an address fixed at genesis</span>
    </div>
    <div>
      <span className="v-fig">27 %</span>
      <span>The block winner, plus half of the fees</span>
    </div>
    <div>
      <span className="v-fig">63 %</span>
      <span>The share pool. A paid share takes 1/1,024 of it: half to its miner, half to the block builder</span>
    </div>
  </div>
);
