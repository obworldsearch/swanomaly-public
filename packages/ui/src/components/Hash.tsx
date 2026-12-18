"use client";
import type { HTMLAttributes } from "react";
import { copyMessage, COPY_RESET_MS, type CopyState } from "./copy.ts";
import { hashParts } from "./hash.ts";
import { Icon } from "./icons.tsx";
import { useCopy } from "./useCopy.ts";
import { cx } from "./util.ts";

/* ---------- Hash and Address ---------- */

export interface HashProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  value: string;
  /** Used in the accessible names: "Copy hash". */
  kind?: "hash" | "address" | "transaction" | "block";
  head?: number;
  tail?: number;
  /** Shows the copy button (default true). */
  copyable?: boolean;
  /** Makes the visible text a link, for explorer pages. */
  href?: string;
  /** Starts in this copy state, for documentation and visual tests. */
  previewState?: CopyState;
  /** Shows the whole value, wrapped, for detail pages. */
  full?: boolean;
  "data-force"?: "hover" | "active" | "focus";
}

const KIND_LABEL = { hash: "hash", address: "address", transaction: "transaction hash", block: "block hash" } as const;

/** JetBrains Mono, middle ellipsis (first 8, last 6). The full value is in the `title` and is what
 * screen readers read; the copy button confirms in text, visually and through a live region. */
export function Hash({ value, kind = "hash", head, tail, copyable = true, href, full = false, previewState, className, "data-force": force, ...rest }: HashProps) {
  const subject = KIND_LABEL[kind];
  const parts = hashParts(value, head, tail);
  const { state, copy } = useCopy(value, COPY_RESET_MS, previewState);
  const shown = full ? value : parts.truncated ? `${parts.head}\u2026${parts.tail}` : value;
  const text = href ? (
    <a className="swn-hash__text" href={href} title={value}>
      <span aria-hidden="true">{shown}</span>
      <span className="swn-sr">{value}</span>
    </a>
  ) : (
    <code className="swn-hash__text" title={value}>
      <span aria-hidden="true">{shown}</span>
      <span className="swn-sr">{value}</span>
    </code>
  );
  return (
    <span {...rest} className={cx("swn-hash", className)} data-full={full || undefined} data-copy-state={state}>
      {text}
      {copyable ? (
        <>
          <button
            type="button"
            className="swn-hash__copy"
            aria-label={`Copy ${subject} ${value}`}
            data-copy-value={value}
            data-force={force}
            onClick={copy}
          >
            <Icon name={state === "copied" ? "check" : "copy"} size={16} />
          </button>
          <span className="swn-hash__status" role="status" data-state={state}>
            <span className="swn-hash__status-text" aria-hidden="true">{state === "idle" ? "" : state === "copied" ? "Copied" : "Copy failed"}</span>
            <span className="swn-sr">{copyMessage(state, subject.charAt(0).toUpperCase() + subject.slice(1))}</span>
          </span>
        </>
      ) : null}
    </span>
  );
}
