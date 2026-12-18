"use client";
// Small building blocks of the wallet screens: balance figure, QR, address blocks, the payment status mark, copy button.
import { type ReactNode, useEffect, useMemo, useRef } from "react";
import { encode as qrEncode } from "uqr";

import { Amount, Icon, type IconName, amountParts, formatAmount, useCopy } from "@swanomaly/ui/components";
import { type AccountKind, chunkAddress } from "@swanomaly/wallet";

import { useCountUp } from "../lib/motion.ts";

/** The page's one h1; focus moves to it when the screen changes, so keyboard and screen-reader users land at the top. */
export function PageTitle({ children, lead, focus = true, hidden = false }: { children: ReactNode; lead?: ReactNode; focus?: boolean; hidden?: boolean }) {
  const ref = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (focus) ref.current?.focus({ preventScroll: true });
  }, [focus]);
  return (
    <header className="w-head" data-hidden={hidden || undefined}>
      <h1 ref={ref} tabIndex={-1} className="t-title">
        {children}
      </h1>
      {lead ? <p className="w-lead">{lead}</p> : null}
    </header>
  );
}

export function Card({ title, aside, children, className = "", tone }: { title?: ReactNode; aside?: ReactNode; children: ReactNode; className?: string; tone?: "danger" }) {
  return (
    <section className={`w-card ${className}`} data-tone={tone}>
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

/** Whole part in full strength, the fraction and the unit lighter; at least two decimals, at most eight. */
function parts(cygnets: number) {
  const p = amountParts(cygnets, 8);
  const trimmed = p.fraction.replace(/0+$/, "");
  return { whole: p.whole, fraction: trimmed.length < 2 ? trimmed.padEnd(2, "0") : trimmed };
}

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
  const p = parts(shown);
  const len = p.whole.length + p.fraction.length + 1;
  return (
    <p className="w-fig" data-testid="balance" data-len={len > 17 ? "xl" : len > 13 ? "l" : undefined}>
      <span aria-hidden="true" className="w-fig__num">
        {p.whole}
        <span className="w-fig__frac">.{p.fraction}</span>
        <span className="w-fig__unit">SWNM</span>
      </span>
      <span className="swn-sr">{label ? `${label}: ` : ""}{formatAmount(cygnets)}</span>
    </p>
  );
}

/* ---------- Addresses ---------- */

export function Qr({ text, size = 232 }: { text: string; size?: number }) {
  const { data, size: n } = useMemo(() => qrEncode(text, { ecc: "M", border: 2 }), [text]);
  const d = useMemo(() => {
    const cells: string[] = [];
    data.forEach((row, y) => row.forEach((on, x) => on && cells.push(`M${x} ${y}h1v1h-1z`)));
    return cells.join("");
  }, [data]);
  return (
    <svg viewBox={`0 0 ${n} ${n}`} width={size} height={size} role="img" aria-label={`QR code of ${text}`} className="w-qr" shapeRendering="crispEdges">
      <path d={d} fill="var(--color-ink-950)" />
    </svg>
  );
}

/**
 * An address in groups of four after its prefix, for reading and checking against another copy. The first and the last group
 * are marked: those are the ones to compare. The full address is available to screen readers and to tests as one string.
 */
export function AddressBlock({ address, check = false, testId }: { address: string; check?: boolean; testId?: string }) {
  const { prefix, groups } = chunkAddress(address);
  return (
    <div className="w-addr">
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

/* ---------- Copy ---------- */

/** Copies `text` and says so: the label changes, a check shows, and a live region announces it. */
export function CopyButton({ text, label, done = "Copied", variant = "secondary", size = "md", fullWidth = false }: { text: string; label: string; done?: string; variant?: "primary" | "secondary" | "ghost"; size?: "sm" | "md" | "lg"; fullWidth?: boolean }) {
  const { state, copy } = useCopy(text);
  return (
    <>
      <button type="button" className="swn-btn" data-variant={variant} data-size={size} data-full={fullWidth || undefined} data-copy-state={state} onClick={() => void copy()}>
        <Icon name={state === "copied" ? "check" : "copy"} size={size === "lg" ? 20 : 16} />
        <span className="swn-btn__label">{state === "copied" ? done : state === "failed" ? "Copy failed: select and copy by hand" : label}</span>
      </button>
      <span className="swn-sr" role="status">
        {state === "copied" ? `${done}.` : ""}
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
