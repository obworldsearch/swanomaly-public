"use client";
// Wallet building blocks that web, desktop and mobile web views can share: the hold-to-send SealPress, the QR plate and the
// balance trail. Styles: "@swanomaly/ui/wallet.css", after the component styles. No inline styles are rendered (the apps'
// Content Security Policy allows only nonce'd styles): progress is written to the element with the CSSOM.
import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from "react";

import { Icon } from "./components/icons.tsx";
import { HOLD_MS, type QrGeometry, dotsPath, holdProgress, trailPath } from "./wallet-logic.ts";

/* ---------- SealPress ---------- */

export interface SealPressProps {
  /** What the button says at rest, for example "Hold to send 1.5 SWNM". */
  label: string;
  /** Said while the button is held. */
  holding?: string;
  hint?: string;
  disabled?: boolean;
  onSeal: () => void;
  "data-testid"?: string;
}

/**
 * The seal-press confirmation (§17.2): the payment leaves only when the button is held until the ring closes. Pointer, Space
 * and Enter all hold it; releasing early cancels. A click that did not come from a pointer or from the keys (a screen
 * reader's "activate") seals at once, because that is already a deliberate act.
 */
export function SealPress({ label, holding = "Keep holding to seal the payment", hint = "Hold the button for a second. Let go to cancel.", disabled = false, onSeal, ...rest }: SealPressProps) {
  const [live, setLive] = useState<"idle" | "holding" | "sealed">("idle");
  const el = useRef<HTMLButtonElement>(null);
  const ring = useRef<SVGCircleElement>(null);
  const start = useRef<number | null>(null);
  const frame = useRef<number | null>(null);
  const seal = useRef(onSeal);
  seal.current = onSeal;
  const hintId = useId();

  const paint = (p: number) => {
    el.current?.style.setProperty("--press", String(p));
    ring.current?.setAttribute("stroke-dashoffset", String(100 - p * 100));
  };
  const stop = (sealed = false) => {
    start.current = null;
    if (frame.current !== null) cancelAnimationFrame(frame.current);
    frame.current = null;
    paint(sealed ? 1 : 0);
    setLive(sealed ? "sealed" : "idle");
  };
  const tick = () => {
    if (start.current === null) return;
    const p = holdProgress(performance.now() - start.current, HOLD_MS);
    paint(p);
    if (p >= 1) {
      stop(true);
      seal.current();
    } else frame.current = requestAnimationFrame(tick);
  };
  const begin = () => {
    if (disabled || start.current !== null) return;
    start.current = performance.now();
    setLive("holding");
    frame.current = requestAnimationFrame(tick);
  };
  useEffect(() => () => stop(), []);
  useEffect(() => {
    if (disabled) stop();
  }, [disabled]);

  return (
    <div className="wl-press">
      <button
        {...rest}
        ref={el}
        type="button"
        className="wl-press__btn"
        disabled={disabled}
        aria-describedby={hintId}
        data-live={live}
        onPointerDown={(e) => {
          if (e.button === 0) begin();
        }}
        onPointerUp={() => stop()}
        onPointerLeave={() => start.current !== null && stop()}
        onPointerCancel={() => stop()}
        onContextMenu={(e) => e.preventDefault()}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            if (!e.repeat) begin();
          }
        }}
        onKeyUp={(e) => {
          if (e.key === "Enter" || e.key === " ") stop();
        }}
        onBlur={() => start.current !== null && stop()}
        onClick={(e) => {
          if (e.detail === 0 && !disabled && start.current === null) {
            stop(true);
            seal.current();
          }
        }}
      >
        <span className="wl-press__fill" aria-hidden="true" />
        <svg className="wl-press__ring" viewBox="0 0 40 40" width="40" height="40" aria-hidden="true" fill="none" strokeLinecap="round">
          <circle cx="20" cy="20" r="16" strokeWidth="3" className="wl-press__track" />
          <g transform="rotate(-90 20 20)">
            <circle ref={ring} cx="20" cy="20" r="16" strokeWidth="3" pathLength="100" strokeDasharray="100" strokeDashoffset="100" className="wl-press__arc" />
          </g>
          <Icon name="lock" size={16} x="12" y="12" />
        </svg>
        <span className="wl-press__label">{live === "holding" ? holding : label}</span>
      </button>
      <p className="wl-press__hint" id={hintId}>
        {hint}
      </p>
      <span className="swn-sr" role="status">
        {live === "holding" ? "Holding" : live === "sealed" ? "Sealed, sending" : ""}
      </span>
    </div>
  );
}

/* ---------- QR plate ---------- */

/**
 * A QR code drawn as three rounded finder squares and round dots on a light plate (a dark code on a light ground scans best,
 * in both themes). The matrix comes from the caller's encoder; the quiet zone is part of the plate.
 */
export function QrPlate({ geometry, label, size = 248, children }: { geometry: QrGeometry; label: string; size?: number; children?: ReactNode }) {
  const d = useMemo(() => dotsPath(geometry.dots), [geometry]);
  return (
    <figure className="wl-qr">
      <svg viewBox={`0 0 ${geometry.size} ${geometry.size}`} width={size} height={size} role="img" aria-label={label} className="wl-qr__svg">
        <path d={d} className="wl-qr__dots" />
        {geometry.finders.map(([x, y]) => (
          <g key={`${x}-${y}`} className="wl-qr__finder">
            <rect x={x + 0.5} y={y + 0.5} width="6" height="6" rx="1.7" fill="none" strokeWidth="1" />
            <rect x={x + 2} y={y + 2} width="3" height="3" rx="0.9" />
          </g>
        ))}
      </svg>
      {children ? <figcaption className="wl-qr__cap">{children}</figcaption> : null}
    </figure>
  );
}

/* ---------- Balance trail ---------- */

/**
 * The balance after each of the last payments, as a calm line. It is built from the real history by `balanceTrail`; the
 * caller passes `null` (and nothing is drawn) when it cannot be built honestly. The last point pulses while the wallet is live.
 */
export function Trail({ values, label, live = false }: { values: readonly number[]; label: string; live?: boolean }) {
  const id = useId().replace(/:/g, "");
  const path = trailPath(values);
  if (!path) return null;
  return (
    <svg className="wl-trail" viewBox="0 0 240 64" role="img" aria-label={label} data-live={live || undefined}>
      <defs>
        <linearGradient id={`g${id}`} x1="0" x2="0" y1="0" y2="1">
          <stop offset="0" stopColor="currentColor" stopOpacity="0.28" />
          <stop offset="1" stopColor="currentColor" stopOpacity="0" />
        </linearGradient>
      </defs>
      <path d={path.area} fill={`url(#g${id})`} stroke="none" />
      <path d={path.line} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" className="wl-trail__line" />
      <circle cx={path.last[0]} cy={path.last[1]} r="3.2" className="wl-trail__dot" />
    </svg>
  );
}
