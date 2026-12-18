import type { HTMLAttributes, ReactNode } from "react";
import { IconButton } from "./Button.tsx";
import { Icon, type IconName } from "./icons.tsx";
import { cx } from "./util.ts";

export type Tone = "neutral" | "info" | "success" | "warning" | "danger";

const TONE_ICON: Record<Tone, IconName> = {
  neutral: "info",
  info: "info",
  success: "check-circle",
  warning: "alert",
  danger: "x-circle",
};

/* ---------- Banner ---------- */

export interface BannerProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  tone?: Tone;
  title: string;
  /** One or two sentences: what happened and what to do. */
  children?: ReactNode;
  action?: ReactNode;
  onDismiss?: () => void;
}

/** Inline message that stays in the flow of the page. Warnings and errors are announced at once, the
 * rest politely. */
export function Banner({ tone = "info", title, children, action, onDismiss, className, ...rest }: BannerProps) {
  return (
    <div {...rest} className={cx("swn-banner", className)} data-tone={tone} role={tone === "danger" || tone === "warning" ? "alert" : "status"}>
      <Icon name={TONE_ICON[tone]} size={20} className="swn-banner__icon" />
      <div className="swn-banner__text">
        <p className="swn-banner__title">{title}</p>
        {children ? <p className="swn-banner__desc">{children}</p> : null}
      </div>
      {action ? <div className="swn-banner__action">{action}</div> : null}
      {onDismiss ? <IconButton label="Dismiss message" icon="x" size="sm" onClick={onDismiss} /> : null}
    </div>
  );
}

/* ---------- Toast ---------- */

export interface ToastProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  tone?: Tone;
  title: string;
  description?: ReactNode;
  action?: ReactNode;
  onDismiss?: () => void;
}

/** A transient confirmation. Put it inside a `ToastRegion`. Errors that need a decision belong in a
 * Banner or a Dialog, not here. */
export function Toast({ tone = "neutral", title, description, action, onDismiss, className, ...rest }: ToastProps) {
  return (
    <div {...rest} className={cx("swn-toast", className)} data-tone={tone} role={tone === "danger" ? "alert" : "status"}>
      <Icon name={TONE_ICON[tone]} size={20} className="swn-toast__icon" />
      <div className="swn-toast__text">
        <p className="swn-toast__title">{title}</p>
        {description ? <p className="swn-toast__desc">{description}</p> : null}
        {action ? <div className="swn-toast__action">{action}</div> : null}
      </div>
      {onDismiss ? <IconButton label="Dismiss notification" icon="x" size="sm" onClick={onDismiss} /> : null}
    </div>
  );
}

export interface ToastRegionProps extends HTMLAttributes<HTMLElement> {
  label?: string;
  /** Lays the toasts out in the flow instead of fixing them to the viewport corner. */
  inline?: boolean;
}

export function ToastRegion({ label = "Notifications", inline = false, className, children, ...rest }: ToastRegionProps) {
  return (
    <section {...rest} aria-label={label} className={cx("swn-toast-region", inline && "swn-toast-region--inline", className)}>
      {children}
    </section>
  );
}

/* ---------- Badge and Chip ---------- */

export type BadgeTone = Tone | "live";

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  tone?: BadgeTone;
  /** A status dot before the text. The text always says the same thing as the colour. */
  dot?: boolean;
  icon?: IconName;
  mono?: boolean;
}

export function Badge({ tone = "neutral", dot = false, icon, mono, className, children, ...rest }: BadgeProps) {
  return (
    <span {...rest} className={cx("swn-badge", mono && "swn-badge--mono", className)} data-tone={tone}>
      {icon ? <Icon name={icon} size={16} /> : dot ? <span className="swn-badge__dot" aria-hidden="true" /> : null}
      {children}
    </span>
  );
}

export interface ChipProps {
  children: string;
  selected?: boolean;
  disabled?: boolean;
  icon?: IconName;
  onClick?: () => void;
  /** Adds a remove button after the label. */
  onRemove?: () => void;
  className?: string;
  "data-force"?: "hover" | "active" | "focus";
}

/** A filter that can be toggled (`aria-pressed`) and, optionally, removed. */
export function Chip({ children, selected = false, disabled, icon, onClick, onRemove, className, "data-force": force }: ChipProps) {
  return (
    <span className={cx("swn-chip", className)} data-selected={selected || undefined} data-removable={onRemove ? true : undefined} data-disabled={disabled || undefined} data-force={force}>
      <button type="button" className="swn-chip__main" aria-pressed={selected} disabled={disabled} onClick={onClick}>
        {selected ? <Icon name="check" size={16} /> : icon ? <Icon name={icon} size={16} /> : null}
        {children}
      </button>
      {onRemove ? (
        <button type="button" className="swn-chip__remove" aria-label={`Remove ${children}`} disabled={disabled} onClick={onRemove}>
          <Icon name="x" size={16} />
        </button>
      ) : null}
    </span>
  );
}

/* ---------- Empty and error states ---------- */

export interface StateProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  title: string;
  /** What is going on and what the person can do next. */
  children?: ReactNode;
  icon?: IconName;
  /** Buttons. The main one first. */
  actions?: ReactNode;
  /** Heading level of the title. */
  headingLevel?: 2 | 3 | 4;
}

function State({ kind, title, children, icon, actions, headingLevel = 3, className, ...rest }: StateProps & { kind: "empty" | "error" }) {
  const H = `h${headingLevel}` as "h2" | "h3" | "h4";
  return (
    <div {...rest} className={cx("swn-state", className)} data-kind={kind}>
      <span className="swn-state__icon"><Icon name={icon ?? (kind === "error" ? "alert" : "inbox")} size={24} /></span>
      <H className="swn-state__title">{title}</H>
      {children ? <p className="swn-state__desc">{children}</p> : null}
      {actions ? <div className="swn-state__actions">{actions}</div> : null}
    </div>
  );
}

/** Nothing to show yet: says why, and what to do. */
export function EmptyState(props: StateProps) {
  return <State {...props} kind="empty" />;
}

export interface ErrorStateProps extends StateProps {
  /** A reference the person can quote to support, never a raw exception text. */
  reference?: string;
}

/** Something failed and the content could not be shown. Plain words, one clear next step. */
export function ErrorState({ reference, children, ...props }: ErrorStateProps) {
  return (
    <State {...props} kind="error" role="alert">
      {children}
      {reference ? <span className="swn-state__ref">Reference <code>{reference}</code></span> : null}
    </State>
  );
}

/* ---------- Skeleton ---------- */

export interface SkeletonProps extends HTMLAttributes<HTMLSpanElement> {
  shape?: "text" | "block" | "circle";
  width?: string;
  height?: string;
}

/** A placeholder with the size of what is coming. Decorative: wrap a group in `SkeletonGroup` so a
 * screen reader hears "Loading" once. */
export function Skeleton({ shape = "text", width, height, className, style, ...rest }: SkeletonProps) {
  return <span {...rest} aria-hidden="true" className={cx("swn-skeleton", className)} data-shape={shape} style={{ ...style, inlineSize: width, blockSize: height ?? (shape === "circle" ? width : undefined) }} />;
}

export function SkeletonGroup({ label = "Loading", children, className, ...rest }: HTMLAttributes<HTMLDivElement> & { label?: string }) {
  return (
    <div {...rest} role="status" aria-busy="true" className={cx("swn-skeleton-group", className)}>
      <span className="swn-sr">{label}</span>
      {children}
    </div>
  );
}
