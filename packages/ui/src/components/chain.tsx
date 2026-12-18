import type { HTMLAttributes, ReactNode } from "react";
import { amountParts, MINUS, type FormatAmountOptions, type Rounding, type SignDisplay } from "./amount.ts";
import { Icon, type IconName } from "./icons.tsx";
import { cx } from "./util.ts";

/* ---------- Amount ---------- */

export interface AmountProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children">, FormatAmountOptions {
  /** Cygnets (1 SWNM = 10^8). `null` or `undefined` is shown as unknown, never as zero. */
  value: bigint | number | string | null | undefined;
  /** Colours the figure and always adds a sign, for a transaction delta. */
  delta?: boolean;
  size?: "md" | "lg";
}

/** SWNM with fixed decimals, tabular figures, the fraction and the unit in a lighter tone. */
export function Amount({ value, decimals, rounding, signDisplay, unit = "SWNM", delta = false, size = "md", className, ...rest }: AmountProps) {
  if (value === null || value === undefined) {
    return (
      <span {...rest} className={cx("swn-amount", className)} data-size={size} data-unknown="">
        <span aria-hidden="true">{"\u2014"}</span>
        <span className="swn-sr">Unknown amount</span>
      </span>
    );
  }
  const p = amountParts(value, decimals, rounding as Rounding | undefined);
  const sign: SignDisplay = delta ? "always" : (signDisplay ?? "auto");
  const zero = !p.negative && p.whole === "0" && /^0*$/.test(p.fraction);
  const prefix = p.negative ? MINUS : sign === "always" && !zero ? "+" : "";
  const tone = delta ? (p.negative ? "out" : zero ? "none" : "in") : undefined;
  return (
    <span {...rest} className={cx("swn-amount", className)} data-size={size} data-tone={tone}>
      <span className="swn-amount__num">
        {prefix}
        {p.whole}
        {p.fraction ? (
          <>
            <span className="swn-amount__dot">.</span>
            <span className="swn-amount__frac">{p.fraction}</span>
          </>
        ) : null}
      </span>
      {unit ? <span className="swn-amount__unit">{unit}</span> : null}
    </span>
  );
}

/* ---------- ProofStatus ---------- */

export type ProofState = "verified" | "replayed" | "pending" | "rejected" | "stale";

const PROOF: Record<ProofState, { icon: IconName; label: string }> = {
  verified: { icon: "shield-check", label: "Verified" },
  replayed: { icon: "refresh", label: "Replayed" },
  pending: { icon: "clock", label: "Pending" },
  rejected: { icon: "x-circle", label: "Rejected" },
  stale: { icon: "dash-circle", label: "Stale" },
};

export const PROOF_STATES = Object.keys(PROOF) as ProofState[];

export interface ProofStatusProps extends HTMLAttributes<HTMLSpanElement> {
  status: ProofState;
  /** Replaces the default word, for example "Replayed by 12 nodes". */
  label?: string;
  size?: "sm" | "md";
}

/** Colour, icon and text, always all three. */
export function ProofStatus({ status, label, size = "md", className, ...rest }: ProofStatusProps) {
  const p = PROOF[status];
  return (
    <span {...rest} className={cx("swn-proof", className)} data-status={status} data-size={size}>
      <Icon name={p.icon} size={16} />
      <span>{label ?? p.label}</span>
    </span>
  );
}

/* ---------- LiveIndicator ---------- */

export interface LiveIndicatorProps extends HTMLAttributes<HTMLSpanElement> {
  state?: "live" | "connecting" | "offline";
  /** Replaces the default word. */
  label?: ReactNode;
}

const LIVE_LABEL = { live: "Live", connecting: "Connecting", offline: "Offline" } as const;

/** An aurora dot with a slow pulse, for live data only. With reduced motion the pulse is a still ring. */
export function LiveIndicator({ state = "live", label, className, ...rest }: LiveIndicatorProps) {
  return (
    <span {...rest} className={cx("swn-live", className)} data-state={state}>
      <span className="swn-live__dot" aria-hidden="true" />
      <span>{label ?? LIVE_LABEL[state]}</span>
    </span>
  );
}

