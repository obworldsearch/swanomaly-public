import type { ReactNode } from "react";
import { Icon } from "./icons.tsx";
import { pageRange, pageSummary } from "./pagination.ts";
import { cx } from "./util.ts";

/* ---------- Breadcrumb ---------- */

export interface Crumb {
  label: string;
  /** Omit on the current page. */
  href?: string;
  /** Monospace, for hashes and addresses. */
  mono?: boolean;
}

export function Breadcrumb({ items, label = "Breadcrumb", className }: { items: readonly Crumb[]; label?: string; className?: string }) {
  return (
    <nav aria-label={label} className={cx("swn-crumbs", className)}>
      <ol className="swn-crumbs__list">
        {items.map((c, i) => {
          const last = i === items.length - 1;
          return (
            <li key={`${i}-${c.label}`} className="swn-crumbs__item">
              {last || !c.href ? (
                <span className="swn-crumbs__current" aria-current={last ? "page" : undefined} data-mono={c.mono || undefined}>{c.label}</span>
              ) : (
                <a className="swn-crumbs__link" href={c.href} data-mono={c.mono || undefined}>{c.label}</a>
              )}
              {last ? null : <Icon name="chevron-right" size={16} className="swn-crumbs__sep" />}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

/* ---------- Pagination ---------- */

export interface PaginationProps {
  /** 1-based current page. */
  page: number;
  pageCount: number;
  /** Links (server-rendered pages). Without it the controls are buttons. */
  hrefFor?: (page: number) => string;
  onPageChange?: (page: number) => void;
  siblings?: number;
  /** "Showing 21 to 40 of 1,204 blocks". */
  summary?: { pageSize: number; total: number; noun: string };
  label?: string;
  className?: string;
}

export function Pagination({ page, pageCount, hrefFor, onPageChange, siblings = 1, summary, label = "Pagination", className }: PaginationProps) {
  const items = pageRange(page, pageCount, siblings);
  const control = (target: number, content: ReactNode, opts: { name: string; current?: boolean; disabled?: boolean; cls?: string }) => {
    const props = {
      className: cx("swn-page", opts.cls),
      "aria-label": opts.name,
      "aria-current": opts.current ? ("page" as const) : undefined,
      "data-current": opts.current || undefined,
    };
    if (hrefFor && !opts.disabled) return <a {...props} href={hrefFor(target)}>{content}</a>;
    return (
      <button {...props} type="button" disabled={opts.disabled} aria-disabled={opts.disabled || undefined} onClick={() => onPageChange?.(target)}>
        {content}
      </button>
    );
  };
  const s = summary ? pageSummary(page, summary.pageSize, summary.total) : null;
  return (
    <nav aria-label={label} className={cx("swn-pagination", className)}>
      {s && summary ? (
        <p className="swn-pagination__summary">
          Showing <strong>{s.from.toLocaleString("en-US")}</strong> to <strong>{s.to.toLocaleString("en-US")}</strong> of <strong>{s.total.toLocaleString("en-US")}</strong> {summary.noun}
        </p>
      ) : <span />}
      <ul className="swn-pagination__list">
        <li>{control(page - 1, <><Icon name="chevron-left" size={16} /><span className="swn-page__text">Previous</span></>, { name: "Previous page", disabled: page <= 1, cls: "swn-page--step" })}</li>
        {items.map((it, i) =>
          it === "gap" ? (
            <li key={`g${i}`} className="swn-page__gap" aria-hidden="true">{"\u2026"}</li>
          ) : (
            <li key={it}>{control(it, it, { name: `Page ${it}`, current: it === page })}</li>
          ),
        )}
        <li>{control(page + 1, <><span className="swn-page__text">Next</span><Icon name="chevron-right" size={16} /></>, { name: "Next page", disabled: page >= pageCount, cls: "swn-page--step" })}</li>
      </ul>
    </nav>
  );
}
