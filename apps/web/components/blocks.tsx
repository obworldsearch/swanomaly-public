// Building blocks shared by the website's pages. They carry the layout and the finish (bands, heads, cards,
// notices, steps) so each page only holds its words, and every page follows one of a few templates:
// a hero, then bands that alternate by one surface step. Server components: nothing here needs a script
// (the copy button is the one small client component, CodeBlock).
import Link from "next/link";
import type { ReactNode } from "react";

import { Icon, type IconName } from "@swanomaly/ui/components";

import { CodeBlock } from "./CodeBlock";
import { LinkButton } from "./LinkButton";
import { PageArt } from "./PageArt";

/** A page: a hero, then sections. */
export function Page({ children }: { children: ReactNode }) {
  return <div className="pg">{children}</div>;
}

/** The title band of a page: eyebrow, title, one lead, the calls to action, and a quiet sky behind. */
export function PageHero({ eyebrow, title, lead, children, seed = 1 }: { eyebrow: string; title: string; lead?: ReactNode; children?: ReactNode; seed?: number }) {
  return (
    <header className="phero grain vignette">
      <PageArt seed={seed} />
      <div className="wrap phero-inner">
        <p className="t-eyebrow enter">{eyebrow}</p>
        <h1 className="t-page enter enter-1">{title}</h1>
        {lead ? <p className="t-lead enter enter-2">{lead}</p> : null}
        {children ? <div className="actions enter enter-3">{children}</div> : null}
      </div>
    </header>
  );
}

/** A band of the page. Bands alternate by one surface step on their own (the stylesheet counts them). */
export function Section({
  id,
  eyebrow,
  title,
  lead,
  children,
  narrow = false,
}: {
  id: string;
  eyebrow?: string;
  title: string;
  lead?: ReactNode;
  children: ReactNode;
  narrow?: boolean;
}) {
  return (
    <section aria-labelledby={id} className="band section pg-s">
      <div className="wrap">
        <header className="section-head reveal">
          {eyebrow ? <p className="t-eyebrow">{eyebrow}</p> : null}
          <h2 id={id} className="t-headline">
            {title}
          </h2>
          {lead ? <p className="t-lead">{lead}</p> : null}
        </header>
        <div className={`pg-body${narrow ? " is-narrow" : ""}`}>{children}</div>
      </div>
    </section>
  );
}

/** Running text, kept to a readable measure. */
export function Prose({ children }: { children: ReactNode }) {
  return <div className="prose">{children}</div>;
}

export type Tone = "info" | "risk" | "note";
const TONE_ICON: Record<Tone, IconName> = { info: "info", risk: "alert", note: "info" };

export function Callout({ tone = "info", title, children }: { tone?: Tone; title?: string; children: ReactNode }) {
  return (
    <aside className={`callout callout-${tone}`} aria-label={title}>
      <Icon name={TONE_ICON[tone]} size={20} />
      <div className="callout-body">
        {title ? <p className="callout-title">{title}</p> : null}
        {children}
      </div>
    </aside>
  );
}

/** A command or a value with its copy button. */
export function Code({ children, label, copyLabel, wrap }: { children: string; label?: string; copyLabel?: string; wrap?: boolean }) {
  return (
    <CodeBlock label={label} copyLabel={copyLabel} wrap={wrap}>
      {children}
    </CodeBlock>
  );
}

/** A grid of facts: a term, its value. */
export function Facts({ items }: { items: ReadonlyArray<readonly [string, ReactNode]> }) {
  return (
    <dl className="facts reveal">
      {items.map(([k, v]) => (
        <div key={k} className="facts-row">
          <dt>{k}</dt>
          <dd>{v}</dd>
        </div>
      ))}
    </dl>
  );
}

export function Cards({ children, cols = 3 }: { children: ReactNode; cols?: 2 | 3 }) {
  return (
    <ul className={`cards cards-${cols}`} role="list">
      {children}
    </ul>
  );
}

export function Card({ title, href, children, tag, family }: { title: string; href?: string; children: ReactNode; tag?: string; family?: string }) {
  const body = (
    <>
      {tag ? <span className="t-eyebrow">{tag}</span> : null}
      {href ? <span className="card-title">{title}</span> : <h3 className="card-title">{title}</h3>}
      <div className="card-body">{children}</div>
      {href ? (
        <span className="card-go">
          Open <Icon name="arrow-right" size={16} />
        </span>
      ) : null}
    </>
  );
  const fam = family ? ` fam-${family}` : "";
  return (
    <li className="reveal">
      {href ? (
        <Link href={href} className={`card${fam}`}>
          {body}
        </Link>
      ) : (
        <div className={`card${fam}`}>{body}</div>
      )}
    </li>
  );
}

/** Numbered steps; a step may hold a command with its copy button. */
export function Steps({ items }: { items: ReadonlyArray<readonly [string, ReactNode]> }) {
  return (
    <ol className="steps" role="list">
      {items.map(([title, body], i) => (
        <li key={title} className="reveal">
          <span className="steps-n" aria-hidden="true">
            {String(i + 1).padStart(2, "0")}
          </span>
          <div className="steps-body">
            <h3 className="steps-title">{title}</h3>
            <div className="steps-text">{body}</div>
          </div>
        </li>
      ))}
    </ol>
  );
}

export type Status = "done" | "now" | "next" | "later";
const STATUS_LABEL: Record<Status, string> = { done: "Done", now: "In progress", next: "Next", later: "Later" };
const STATUS_ICON: Record<Status, IconName> = { done: "check-circle", now: "activity", next: "clock", later: "dash-circle" };

/** Status as icon, word and colour: never colour alone. */
export function StatusChip({ status }: { status: Status }) {
  return (
    <span className={`status-chip status-${status}`}>
      <Icon name={STATUS_ICON[status]} size={16} />
      {STATUS_LABEL[status]}
    </span>
  );
}

export interface Milestone {
  title: string;
  status: Status;
  body: ReactNode;
}

export function Timeline({ phases }: { phases: ReadonlyArray<{ id: string; when: string; title: string; status: Status; items: readonly Milestone[] }> }) {
  return (
    <ol className="timeline" role="list">
      {phases.map((p) => (
        <li key={p.id} aria-labelledby={p.id} className="tl-phase">
          <span className="timeline-dot" aria-hidden="true" data-status={p.status} />
          <div className="tl-head reveal">
            <div className="tl-when">
              <span className="t-eyebrow">{p.when}</span>
              <StatusChip status={p.status} />
            </div>
            <h3 id={p.id} className="t-title">
              {p.title}
            </h3>
          </div>
          <ul className="tl-items" role="list">
            {p.items.map((m) => (
              <li key={m.title} className="tl-item reveal">
                <p className="tl-item-head">
                  <strong>{m.title}</strong>
                  <StatusChip status={m.status} />
                </p>
                <div className="tl-item-body">{m.body}</div>
              </li>
            ))}
          </ul>
        </li>
      ))}
    </ol>
  );
}

/** A question and its answer, open or closed without script. */
export function Faq({ items }: { items: ReadonlyArray<{ q: string; a: ReactNode }> }) {
  return (
    <div className="faq-acc reveal">
      {items.map(({ q, a }) => (
        <details key={q}>
          <summary>{q}</summary>
          <div className="faq-a">{a}</div>
        </details>
      ))}
    </div>
  );
}

/** A big figure with its label, for the places a number is the content. Unknown is written, never 0. */
export function Figures({ items }: { items: ReadonlyArray<readonly [label: string, value: string, note?: string]> }) {
  return (
    <dl className="figures reveal">
      {items.map(([label, value, note]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>
            <span className={`fig${value === "Unknown" ? "" : ""}`} data-unknown={value === "Unknown" ? "" : undefined}>
              {value}
            </span>
            {note ? <span className="fig-note">{note}</span> : null}
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** Calls to action keep the design-system button. */
export function ButtonLink({ href, children, variant = "primary", external = false, arrow = false }: { href: string; children: ReactNode; variant?: "primary" | "ghost" | "secondary"; external?: boolean; arrow?: boolean }) {
  return (
    <LinkButton href={href} variant={variant === "ghost" ? "secondary" : variant} external={external} arrow={arrow}>
      {children}
    </LinkButton>
  );
}
