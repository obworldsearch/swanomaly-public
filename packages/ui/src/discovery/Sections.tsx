// The server-rendered parts of the discovery experience: the hero, the three things that must not share a name, the proud empty ledger,
// the ledger's cards, and what the page never does. Nothing here needs a script. Every figure comes from the signed ledger file or from
// the published counts; where there is none, the state says so in words and never as a zero.
import type { ReactNode } from "react";

import { Banner } from "../components/feedback.tsx";
import { Icon } from "../components/icons.tsx";
import { Seal } from "../Seal.tsx";
import { CAVEAT, CRITERIA, NEVER, RUNGS } from "./content.ts";
import { entryHref } from "./ledger.ts";
import type { VerifiedLedger } from "./verify.ts";

/** Published counts of the network (ADR 0107), when the founder publishes them. */
export interface Counts {
  candidates: number;
  confirmed: number;
}

const whole = (n: number) => n.toLocaleString("en-US");

/* ---------- Hero ---------- */

/** A field of faint dots with one ring: rare outcomes are everywhere, and one of them is only a candidate. Decorative. */
function Field() {
  const dots = Array.from({ length: 110 }, (_, i) => {
    // A fixed scatter (no random call), so server and browser draw the same picture.
    const a = Math.sin(i * 12.9898 + 4.1) * 43758.5453;
    const b = Math.sin(i * 78.233 + 1.7) * 24634.6345;
    return { x: (a - Math.floor(a)) * 1000, y: (b - Math.floor(b)) * 400, k: i % 7 };
  });
  return (
    <svg className="dsc-field" viewBox="0 0 1000 400" aria-hidden="true" focusable="false" preserveAspectRatio="xMaxYMid slice">
      {dots.map((d, i) => (
        <circle key={i} className="dsc-field__dot" data-k={d.k} cx={d.x} cy={d.y} r={d.k === 0 ? 3.2 : 2} />
      ))}
      <circle className="dsc-field__ring" cx="880" cy="300" r="22" />
      <circle className="dsc-field__core" cx="880" cy="300" r="4.5" />
    </svg>
  );
}

const JUMPS = [
  ["ledger", "The ledger"],
  ["criteria", "The four proofs"],
  ["kinds", "Score, candidate, discovery"],
  ["path", "The path"],
  ["bias", "Why mining never proves"],
] as const;

export function Hero({ ledger, title, lead }: { ledger: VerifiedLedger | null; title: string; lead: ReactNode }) {
  const confirmed = ledger === null ? "None published" : ledger.ledger.entries.length === 0 ? "None" : whole(ledger.ledger.entries.length);
  return (
    <header className="dsc-hero">
      <Field />
      <div className="dsc-wrap dsc-hero__inner">
        <p className="dsc-eyebrow dsc-enter">Discoveries</p>
        <h1 className="dsc-h1 dsc-enter dsc-enter--1">{title}</h1>
        <p className="dsc-lead dsc-enter dsc-enter--2">{lead}</p>
        <dl className="dsc-facts dsc-enter dsc-enter--3">
          <div>
            <dt>Proofs a discovery needs</dt>
            <dd>{CRITERIA.length}</dd>
          </div>
          <div>
            <dt>Who can confirm one</dt>
            <dd>The founder, with two keys</dd>
          </div>
          <div>
            <dt>Confirmed so far</dt>
            <dd data-unknown={ledger === null || undefined}>{confirmed}</dd>
          </div>
        </dl>
        <nav aria-label="On this page" className="dsc-jumps dsc-enter dsc-enter--4">
          {JUMPS.map(([id, label]) => (
            <a key={id} href={`#${id}`}>
              {label}
            </a>
          ))}
        </nav>
      </div>
    </header>
  );
}

/* ---------- Section frame ---------- */

export function Band({ id, eyebrow, title, lead, children, tone }: { id: string; eyebrow?: string; title: string; lead?: ReactNode; children: ReactNode; tone?: "sunk" }) {
  return (
    <section id={id} aria-labelledby={`${id}-h`} className="dsc-band" data-tone={tone}>
      <div className="dsc-wrap">
        <header className="dsc-head dsc-reveal">
          {eyebrow ? <p className="dsc-eyebrow">{eyebrow}</p> : null}
          <h2 id={`${id}-h`} className="dsc-h2">
            {title}
          </h2>
          {lead ? <p className="dsc-lead">{lead}</p> : null}
        </header>
        {children}
      </div>
    </section>
  );
}

/* ---------- Score, candidate, discovery ---------- */

function RungArt({ kind }: { kind: "score" | "candidate" | "discovery" }) {
  if (kind === "score")
    return (
      <svg viewBox="0 0 96 56" aria-hidden="true" focusable="false" className="dsc-art">
        <rect className="dsc-art__a" x="8" y="30" width="14" height="20" rx="2" />
        <rect className="dsc-art__a" x="30" y="22" width="14" height="28" rx="2" />
        <rect className="dsc-art__a" x="52" y="34" width="14" height="16" rx="2" />
        <line className="dsc-art__line" x1="4" x2="92" y1="26" y2="26" />
      </svg>
    );
  if (kind === "candidate")
    return (
      <svg viewBox="0 0 96 56" aria-hidden="true" focusable="false" className="dsc-art">
        {[[10, 14], [24, 40], [34, 20], [46, 44], [58, 12], [70, 36], [82, 22], [18, 28], [64, 48]].map(([x, y], i) => (
          <circle key={i} className="dsc-art__a" cx={x} cy={y} r="3" />
        ))}
        <circle className="dsc-art__ring" cx="58" cy="12" r="8" />
      </svg>
    );
  return (
    <svg viewBox="0 0 96 56" aria-hidden="true" focusable="false" className="dsc-art">
      <circle className="dsc-art__seal" cx="48" cy="28" r="22" />
      {[0, 1, 2, 3].map((i) => (
        <circle key={i} className="dsc-art__b" cx={48 + 22 * Math.cos((i * Math.PI) / 2 + Math.PI / 4)} cy={28 + 22 * Math.sin((i * Math.PI) / 2 + Math.PI / 4)} r="3.2" />
      ))}
      <path className="dsc-art__tick" d="m40 28.5 5.5 5.5L57 22" />
    </svg>
  );
}

export function Kinds({ aiHref }: { aiHref?: string }) {
  return (
    <ol className="dsc-kinds" role="list">
      {RUNGS.map((r, i) => (
        <li key={r.key} className="dsc-kind dsc-reveal" data-kind={r.key}>
          <RungArt kind={r.key} />
          <p className="dsc-eyebrow">{["Measurement", "Proposal", "Confirmed"][i]}</p>
          <h3 className="dsc-h3">{r.name}</h3>
          <p className="dsc-kind__tag">{r.tagline}</p>
          <p>{r.body}</p>
          <p className="dsc-kind__never">
            <Icon name="x-circle" size={16} />
            <span>{r.never}</span>
          </p>
          <p className="dsc-kind__where">
            {r.key === "score" && aiHref ? (
              <>
                Shown as a measurement, per table, on <a href={aiHref}>the AI page</a> of the explorer.
              </>
            ) : (
              r.where
            )}
          </p>
        </li>
      ))}
    </ol>
  );
}

/* ---------- The ledger ---------- */

/** The empty ledger, drawn as an open vault: four empty slots for the four proofs and an empty seal for the signature. */
export function Vault() {
  const slot = (i: number) => {
    const a = (i * Math.PI) / 2 + Math.PI / 4;
    return { x: 160 + 108 * Math.cos(a), y: 160 + 108 * Math.sin(a), letter: CRITERIA[i]!.letter };
  };
  return (
    <svg className="dsc-vault" viewBox="0 0 320 320" aria-hidden="true" focusable="false">
      <circle className="dsc-vault__outer" cx="160" cy="160" r="148" />
      <circle className="dsc-vault__inner" cx="160" cy="160" r="108" />
      {[0, 1, 2, 3].map((i) => {
        const s = slot(i);
        return (
          <g key={i} className="dsc-vault__slot">
            <line x1="160" y1="160" x2={s.x} y2={s.y} />
            <circle cx={s.x} cy={s.y} r="26" />
            <text x={s.x} y={s.y + 6} textAnchor="middle">
              {s.letter}
            </text>
          </g>
        );
      })}
      <path className="dsc-vault__seal" d="M160 118 197 139v42L160 202 123 181v-42Z" />
      <g className="dsc-vault__lock">
        <rect x="150" y="155" width="20" height="16" rx="3" />
        <path d="M154 155v-5a6 6 0 0 1 12 0v5" />
      </g>
    </svg>
  );
}

function Pips() {
  return (
    <ul className="dsc-pips" aria-label="The four proofs, all on record">
      {CRITERIA.map((c) => (
        <li key={c.key}>
          <Icon name="check" size={16} />
          <span className="dsc-pips__l" aria-hidden="true">
            {c.letter}
          </span>
          <span className="swn-sr">{`Proof ${c.letter}, ${c.name}: on record`}</span>
        </li>
      ))}
      <li className="dsc-pips__sig">
        <Icon name="shield-check" size={16} />
        <span>Signed</span>
      </li>
    </ul>
  );
}

export function LedgerList({ ledger, detailBase }: { ledger: VerifiedLedger; detailBase: string }) {
  return (
    <ul className="dsc-entries" role="list">
      {ledger.ledger.entries.map((e) => (
        <li key={e.number} className="dsc-entry dsc-reveal">
          <div className="dsc-entry__seal">
            <Seal hash={e.block.hash} height={e.block.height} tableId={e.table.id} size={132} />
          </div>
          <div className="dsc-entry__body">
            <p className="dsc-eyebrow">
              Swanomaly Discovery #{e.number} <span className="dsc-dotsep">&middot;</span> {e.table.code} version {e.table.version}
            </p>
            <h3 className="dsc-h3 dsc-entry__title">
              <a href={entryHref(detailBase, e.number)}>{e.title}</a>
            </h3>
            <p className="dsc-entry__sum">{e.summary}</p>
            <Pips />
          </div>
        </li>
      ))}
    </ul>
  );
}

export function LedgerSection({ ledger, detailBase, counts, rawHref }: { ledger: VerifiedLedger | null; detailBase: string; counts?: Counts | null; rawHref?: string }) {
  const n = ledger?.ledger.entries.length ?? null;
  const mismatch = counts && counts.confirmed !== (n ?? 0);
  return (
    <div className="dsc-ledger">
      {ledger?.fixture ? (
        <Banner tone="warning" title="Test entries">
          This ledger holds FIXTURE entries made for tests and screenshots. None of it is a real finding.
        </Banner>
      ) : null}
      {mismatch ? (
        <Banner tone="warning" title="The counts and the ledger disagree">
          The published counts report {whole(counts.confirmed)} confirmed; the signed ledger holds {whole(n ?? 0)}. Trust the signed ledger: it is the only list a founder signature covers.
        </Banner>
      ) : null}
      {n === null || n === 0 ? (
        <div className="dsc-empty dsc-reveal">
          <Vault />
          <div className="dsc-empty__text">
            <p className="dsc-eyebrow">{n === 0 ? "A signed ledger, with no entry" : "Nothing published"}</p>
            <h3 className="dsc-h2">No discovery has been confirmed.</h3>
            <p className="dsc-lead">
              This is where a confirmed discovery is listed, if the founder ever confirms one: its title, the four proofs with their records, the winning block it came from, and the check of the founder&apos;s signatures.
            </p>
            <ul className="dsc-empty__rules" role="list">
              <li>
                <Icon name="lock" size={20} />
                <span>
                  <strong>Only the founder can add an entry.</strong> No miner, no score and no model can.
                </span>
              </li>
              <li>
                <Icon name="layers" size={20} />
                <span>
                  <strong>All four proofs first.</strong> A rare outcome without them stays a candidate and is not listed.
                </span>
              </li>
              <li>
                <Icon name="shield-check" size={20} />
                <span>
                  <strong>Two founder keys.</strong> The signatures cover the exact text shown, so a changed word breaks them.
                </span>
              </li>
            </ul>
            <p className="dsc-fine">An empty ledger is a normal state, not a gap. Nothing here promises that an entry will ever appear.</p>
          </div>
        </div>
      ) : (
        <>
          <LedgerList ledger={ledger!} detailBase={detailBase} />
          <p className="dsc-fine">
            {CAVEAT}
            {rawHref ? (
              <>
                {" "}
                <a href={rawHref}>Download the signed ledger</a> to check it yourself.
              </>
            ) : null}
          </p>
        </>
      )}
      {counts ? (
        <>
          <dl className="dsc-counts">
            <div>
              <dt>Candidates opened, network-wide</dt>
              <dd>{whole(counts.candidates)}</dd>
            </div>
            <div>
              <dt>Confirmed, per the published counts</dt>
              <dd>{whole(counts.confirmed)}</dd>
            </div>
          </dl>
          <p className="dsc-fine">Counts published by the founder, with no content. A candidate is not a discovery.</p>
        </>
      ) : null}
    </div>
  );
}

/* ---------- What this page never does ---------- */

export function Never() {
  return (
    <ul className="dsc-never" role="list">
      {NEVER.map((t) => (
        <li key={t} className="dsc-reveal">
          <Icon name="x-circle" size={20} />
          <span>{t}</span>
        </li>
      ))}
    </ul>
  );
}
