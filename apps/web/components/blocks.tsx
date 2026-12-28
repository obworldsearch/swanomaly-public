// Building blocks shared by the website's pages: the scene with the title over it, then sections of text cut by hairlines. They carry
// the layout and the finish, so each page only holds its words. Server components: nothing here needs a script (the copy button and the
// scene are the two client components).
import Link from "next/link";
import type { ReactNode } from "react";

import { Icon, type IconName } from "@swanomaly/ui/components";
import { type SceneSpec, Stage } from "@swanomaly/ui/stage";

import { CodeBlock } from "./CodeBlock";
import { LinkButton } from "./LinkButton";

/** A page: a hero, then sections. */
export function Page({ children }: { children: ReactNode }) {
  return <div className="pg">{children}</div>;
}

/** The top of a page: its scene, the title, one lead and the calls to action. Without a scene, a band of quiet sky. */
export function PageHero({ over, title, lead, children, scene, sceneKey, hint }: { over?: ReactNode; title: ReactNode; lead?: ReactNode; children?: ReactNode; scene?: SceneSpec; sceneKey?: string; hint?: ReactNode }) {
  return (
    <Stage scene={scene ?? { kind: "haze" }} sceneKey={sceneKey} hint={hint} size={scene ? "short" : "band"}>
      {over ? <p className="v-over">{over}</p> : null}
      <h1 className="v-h1 is-md">{title}</h1>
      {lead ? <p className="v-lede">{lead}</p> : null}
      {children ? <div className="v-btns">{children}</div> : null}
    </Stage>
  );
}

/** A section of the page: its heading on the left on a wide screen, its text beside it. `wide` puts the text under the heading, across the page. */
export function Section({ id, title, lead, children, wide = false }: { id: string; title: string; lead?: ReactNode; children: ReactNode; wide?: boolean }) {
  return (
    <section aria-labelledby={id} className={`v-sec pg-s${wide ? " is-wide" : ""}`}>
      <header className="pg-head">
        <h2 id={id} className="v-h2">
          {title}
        </h2>
        {lead ? <p className="v-lede">{lead}</p> : null}
      </header>
      <div className="pg-body">{children}</div>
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
    <dl className="facts">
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
    <li>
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
        <li key={title}>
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
          <div className="tl-head">
            <div className="tl-when">
              <span className="t-eyebrow">{p.when}</span>
              <StatusChip status={p.status} />
            </div>
            <h3 id={p.id} className="v-h3">
              {p.title}
            </h3>
          </div>
          <ul className="tl-items" role="list">
            {p.items.map((m) => (
              <li key={m.title} className="tl-item">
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
    <div className="faq-acc">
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
    <dl className="figures">
      {items.map(([label, value, note]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>
            <span className="fig" data-unknown={value === "Unknown" ? "" : undefined}>
              {value}
            </span>
            {note ? <span className="fig-note">{note}</span> : null}
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** Where the coins of a block go, once the launch ramp is over. */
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
      <span>The share pool. Good runs are paid even when they do not win, with or without a mining pool</span>
    </div>
  </div>
);

/** A call to action of a page: the first one is the primary button. */
export function ButtonLink({ href, children, variant = "primary", external = false }: { href: string; children: ReactNode; variant?: "primary" | "secondary"; external?: boolean }) {
  return (
    <LinkButton href={href} variant={variant} external={external}>
      {children}
    </LinkButton>
  );
}
