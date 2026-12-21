"use client";
// Building blocks of the wallet screens: balance figure, address blocks, the payment status mark, the timeline, copy buttons,
// the steps of a flow, the recovery words and the hybrid emblem.
import { type ReactNode, useEffect, useRef } from "react";

import { Amount, Icon, type IconName, formatAmount, useCopy } from "@swanomaly/ui/components";
import { splitBalance } from "@swanomaly/ui/wallet";
import { type AccountKind, chunkAddress } from "@swanomaly/wallet";

import { useCountUp } from "../lib/motion.ts";

/** The page's one h1; focus moves to it when the screen changes, so keyboard and screen-reader users land at the top. */
export function PageTitle({ children, lead, focus = true, hidden = false, eyebrow }: { children: ReactNode; lead?: ReactNode; focus?: boolean; hidden?: boolean; eyebrow?: ReactNode }) {
  const ref = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (focus) ref.current?.focus({ preventScroll: true });
  }, [focus]);
  return (
    <header className="w-head" data-hidden={hidden || undefined}>
      {eyebrow ? <span className="w-eyebrow">{eyebrow}</span> : null}
      <h1 ref={ref} tabIndex={-1} className="t-title">
        {children}
      </h1>
      {lead ? <p className="w-lead">{lead}</p> : null}
    </header>
  );
}

export function Card({ title, aside, children, className = "", tone, lift = false }: { title?: ReactNode; aside?: ReactNode; children: ReactNode; className?: string; tone?: "danger" | "positive"; lift?: boolean }) {
  return (
    <section className={`w-card ${className}`} data-tone={tone} data-lift={lift || undefined}>
      {title || aside ? (
        <header className="w-card__head">
          {title ? <h2 className="w-card__title">{title}</h2> : <span />}
          {aside}
        </header>
      ) : null}
      {children}
    </section>
  );
}

/** An address in a line of text: the prefix and the first characters, then the last four. */
export const shortAddress = (a: string) => (a.length <= 16 ? a : `${a.slice(0, 10)}…${a.slice(-4)}`);

/** A label and a value on one row of a definition list. */
export function Fact({ label, children, strong = false }: { label: string; children: ReactNode; strong?: boolean }) {
  return (
    <div className="w-fact" data-strong={strong || undefined}>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

/* ---------- Balance ---------- */

/**
 * The balance as the headline figure (the fluid data-xl size). It rolls up to its value once, gently; `null` means the balance
 * is not known and shows a dash, never 0. Screen readers get the exact value, not the rolling digits.
 */
export function BalanceFigure({ cygnets, id, label }: { cygnets: number | null; id: string; label?: string }) {
  const shown = useCountUp(cygnets, id);
  if (shown === null || cygnets === null) {
    return (
      <p className="w-fig" data-unknown="" data-testid="balance">
        <span aria-hidden="true">{"\u2014"}</span>
        <span className="swn-sr">Balance not known yet</span>
      </p>
    );
  }
  const p = splitBalance(shown);
  const len = p.whole.length + p.fraction.length + 1;
  return (
    <p className="w-fig" data-testid="balance" data-len={len > 17 ? "xl" : len > 13 ? "l" : undefined}>
      <span aria-hidden="true" className="w-fig__num">
        {p.whole}
        <span className="w-fig__frac">.{p.fraction}</span>
        <span className="w-fig__unit">SWNM</span>
      </span>
      <span className="swn-sr">
        {label ? `${label}: ` : ""}
        {formatAmount(cygnets)}
      </span>
    </p>
  );
}

/* ---------- Addresses ---------- */

/**
 * An address in groups of four after its prefix, for reading and checking against another copy. The first and the last group
 * are marked: those are the ones to compare. The full address is available to screen readers and to tests as one string.
 */
export function AddressBlock({ address, check = false, testId, flash = false }: { address: string; check?: boolean; testId?: string; flash?: boolean }) {
  const { prefix, groups } = chunkAddress(address);
  return (
    <div className="w-addr" data-flash={flash || undefined}>
      <span className="swn-sr" data-testid={testId}>
        {address}
      </span>
      <div className="w-addr__chunks" aria-hidden="true">
        <span className="w-addr__prefix">{prefix}</span>
        {groups.map((g, i) => (
          <span key={i} className="w-addr__group" data-edge={check && (i === 0 || i === groups.length - 1) ? "" : undefined}>
            {g}
          </span>
        ))}
      </div>
    </div>
  );
}

export const KIND_LABEL: Record<AccountKind, string> = { hybrid: "Hybrid address", classical: "Classical address" };
export const KIND_ICON: Record<AccountKind, IconName> = { hybrid: "shield-check", classical: "lock" };
export const KIND_SHORT: Record<AccountKind, string> = { hybrid: "Hybrid", classical: "Classical" };

/* ---------- Copy ---------- */

/** Copies `text` and says so: the label changes, a check shows, and a live region announces it. */
export function CopyButton({ text, label, done = "Copied", variant = "secondary", size = "md", fullWidth = false, onCopied }: { text: string; label: string; done?: string; variant?: "primary" | "secondary" | "ghost"; size?: "sm" | "md" | "lg"; fullWidth?: boolean; onCopied?: () => void }) {
  const { state, copy } = useCopy(text);
  return (
    <>
      <button
        type="button"
        className="swn-btn"
        data-variant={variant}
        data-size={size}
        data-full={fullWidth || undefined}
        data-copy-state={state}
        onClick={() => {
          void copy().then(() => onCopied?.());
        }}
      >
        <Icon name={state === "copied" ? "check" : "copy"} size={size === "lg" ? 20 : 16} />
        <span className="swn-btn__label">{state === "copied" ? done : state === "failed" ? "Copy failed: select and copy by hand" : label}</span>
      </button>
      <span className="swn-sr" role="status">
        {state === "copied" ? `${done}.` : ""}
      </span>
    </>
  );
}

/** A small icon-only copy button for a row (an address in a list). */
export function CopyIcon({ text, label }: { text: string; label: string }) {
  const { state, copy } = useCopy(text);
  return (
    <>
      <button type="button" className="w-copy" data-copy-state={state} aria-label={state === "copied" ? `${label}: copied` : label} onClick={() => void copy()}>
        <Icon name={state === "copied" ? "check" : "copy"} size={16} />
      </button>
      <span className="swn-sr" role="status">
        {state === "copied" ? "Copied." : ""}
      </span>
    </>
  );
}

/* ---------- Payment status ---------- */

export type MarkState = "sending" | "pending" | "confirmed" | "failed";

/**
 * The calm mark of a payment: a ring that turns slowly while the network works, closes into a check when a block includes
 * the payment (one soft halo, no confetti), or a cross when nothing was sent. Without motion it is the final picture.
 */
export function StatusMark({ state }: { state: MarkState }) {
  return (
    <span className="w-mark" data-state={state} aria-hidden="true">
      <svg viewBox="0 0 96 96" width="96" height="96" fill="none" strokeLinecap="round" strokeLinejoin="round">
        <circle className="w-mark__track" cx="48" cy="48" r="42" strokeWidth="3" />
        <g transform="rotate(-90 48 48)">
          <circle className="w-mark__ring" cx="48" cy="48" r="42" strokeWidth="3" pathLength="100" />
        </g>
        <path className="w-mark__check" d="M31 49.5 43.5 62 66 35" strokeWidth="4" pathLength="100" />
        <path className="w-mark__cross" d="M36 36l24 24M60 36 36 60" strokeWidth="4" pathLength="100" />
      </svg>
      <span className="w-mark__halo" />
    </span>
  );
}

/** A signed amount, coloured and prefixed (never colour alone). */
export function Delta({ value, size = "md" }: { value: number | null; size?: "md" | "lg" }) {
  return value === null ? <Amount value={null} /> : <Amount value={value} delta={value !== 0} signDisplay="always" size={size} />;
}

/* ---------- Timeline ---------- */

export interface TimelineItem {
  label: string;
  detail?: ReactNode;
  state: "done" | "current" | "todo" | "failed";
}

/** What happened to a payment, step by step: done, happening now, or still to come. State is text, icon and colour. */
export function Timeline({ items, label }: { items: readonly TimelineItem[]; label: string }) {
  return (
    <ol className="w-tl" aria-label={label}>
      {items.map((it) => (
        <li key={it.label} className="w-tl__item" data-state={it.state} aria-current={it.state === "current" ? "step" : undefined}>
          <span className="w-tl__dot" aria-hidden="true">
            {it.state === "done" ? <Icon name="check" size={16} /> : it.state === "failed" ? <Icon name="x" size={16} /> : null}
          </span>
          <span className="w-tl__text">
            <span className="w-tl__label">
              {it.label}
              <span className="swn-sr">{it.state === "done" ? " (done)" : it.state === "current" ? " (happening now)" : it.state === "failed" ? " (did not happen)" : " (not yet)"}</span>
            </span>
            {it.detail ? <span className="w-tl__detail">{it.detail}</span> : null}
          </span>
        </li>
      ))}
    </ol>
  );
}

/* ---------- Stepper ---------- */

/** The steps of a flow, numbered; the current one is announced, finished ones show a check. */
export function Stepper({ steps, current, label = "Steps" }: { steps: readonly string[]; current: number; label?: string }) {
  return (
    <ol className="w-steps" aria-label={label}>
      {steps.map((s, i) => (
        <li key={s} className="w-steps__item" data-state={i < current ? "done" : i === current ? "current" : "todo"} aria-current={i === current ? "step" : undefined}>
          <span className="w-steps__dot" aria-hidden="true">
            {i < current ? <Icon name="check" size={16} /> : i + 1}
          </span>
          <span className="w-steps__label">
            {s}
            {i < current ? <span className="swn-sr"> (done)</span> : null}
          </span>
        </li>
      ))}
    </ol>
  );
}

export function Words({ phrase }: { phrase: string }) {
  return (
    <ol className="w-words" aria-label="Recovery phrase">
      {phrase.split(" ").map((w, i) => (
        <li key={i}>
          <span className="w-words__n" aria-hidden="true">
            {i + 1}
          </span>
          <span>{w}</span>
        </li>
      ))}
    </ol>
  );
}

/* ---------- Emblem ---------- */

/**
 * Two keys, one seal: the Ed25519 ring and the ML-DSA-65 ring overlap, and the payment is valid only where both agree. It
 * turns slowly; without motion it is a still picture with the same meaning.
 */
export function Emblem({ size = 168 }: { size?: number }) {
  return (
    <svg className="w-emblem" viewBox="0 0 200 140" width={size} height={Math.round((size * 140) / 200)} aria-hidden="true" focusable="false" fill="none">
      <g className="w-emblem__orbit">
        <circle cx="100" cy="70" r="62" className="w-emblem__orbit-ring" strokeWidth="1" strokeDasharray="2 7" />
        <circle cx="100" cy="8" r="3" className="w-emblem__orbit-dot" />
      </g>
      <circle cx="76" cy="70" r="38" className="w-emblem__ring w-emblem__ring--a" strokeWidth="2" />
      <circle cx="124" cy="70" r="38" className="w-emblem__ring w-emblem__ring--b" strokeWidth="2" />
      <path d="M100 38.2a38 38 0 0 1 0 63.6 38 38 0 0 1 0-63.6Z" className="w-emblem__vesica" />
      <path d="m89 70.5 8 8 15-17" className="w-emblem__check" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" pathLength="100" />
    </svg>
  );
}
