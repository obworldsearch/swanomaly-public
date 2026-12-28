// The frame of the research pages: a title, the eight tabs, and the two kinds of line a study is told in.
import Link from "next/link";
import type { ReactNode } from "react";

import { Stage } from "@swanomaly/ui/stage";

import { RESEARCH_TABS } from "@/lib/nav";
import type { Failure, Finding } from "@/lib/research";
import { subjectName } from "@/lib/subjects";

import { LoadError } from "./Phase";

export type ResearchTab = (typeof RESEARCH_TABS)[number]["href"];

export const ResearchTabs = ({ at }: { at?: ResearchTab }) => (
  <nav className="v-tabs" aria-label="Research pages">
    {RESEARCH_TABS.map((t) => (
      <Link key={t.href} href={t.href} aria-current={t.href === at ? "page" : undefined}>
        {t.label}
      </Link>
    ))}
  </nav>
);

/** A page of the research section without a scene of its own: a band of sky, then the tabs. */
export const ResearchPage = ({ at, title, lede, children }: { at: ResearchTab; title: string; lede: ReactNode; children: ReactNode }) => (
  <>
    <Stage scene={{ kind: "haze" }} size="band">
      <h1 className="v-h1 is-md">{title}</h1>
      <p className="v-lede">{lede}</p>
    </Stage>
    <ResearchTabs at={at} />
    {children}
  </>
);

export const ResearchDown = ({ what }: { what: string }) => (
  <section className="v-sec">
    <LoadError title={`${what} did not load`} headingLevel={2}>
      The research service did not answer. Reload the page to try again. The chain itself is not affected.
    </LoadError>
  </section>
);

export const strong = (level: string): boolean => /passes|indep/.test(level);

export const FindingLine = ({ r, subject = true }: { r: Finding; subject?: boolean }) => (
  <details className="v-fold">
    <summary>
      <span>{r.title}</span>
      <span className={`v-state ${strong(r.level) ? "is-ok" : ""}`}>{r.level}</span>
    </summary>
    <div className="v-fold__body">
      <p>{r.text}</p>
      {r.value === null ? null : (
        <p>
          <b>Value:</b> {r.value}
        </p>
      )}
      {r.limits ? (
        <p>
          <b>Limits:</b> {r.limits}
        </p>
      ) : null}
      {subject ? <p className="v-faint v-small">{subjectName(r.domain)}</p> : null}
    </div>
  </details>
);

export const FailureLine = ({ r, subject = true }: { r: Failure; subject?: boolean }) => (
  <details className="v-fold">
    <summary>
      <span>{r.title}</span>
      <span className="v-state is-no">failure</span>
    </summary>
    <div className="v-fold__body">
      {r.text ? <p>{r.text}</p> : null}
      {subject || !r.text ? <p className="v-faint v-small">{subjectName(r.domain)}</p> : null}
    </div>
  </details>
);
