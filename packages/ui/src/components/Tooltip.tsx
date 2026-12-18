"use client";
import { cloneElement, useId, type KeyboardEvent, type ReactElement, type ReactNode } from "react";
import { cx } from "./util.ts";

export interface TooltipProps {
  /** Short plain text. Never the only place an essential instruction lives. */
  content: ReactNode;
  placement?: "top" | "bottom";
  /** The one focusable trigger. It gets `aria-describedby`. */
  children: ReactElement<{ "aria-describedby"?: string }>;
  className?: string;
}

/** CSS-driven: appears on hover (after a short delay) and on keyboard focus of the trigger, stays while
 * the pointer is over it (WCAG 1.4.13: hoverable, persistent) and is dismissed with Escape. */
export function Tooltip({ content, placement = "top", children, className }: TooltipProps) {
  const id = useId();
  const dismiss = (e: KeyboardEvent<HTMLSpanElement>) => {
    if (e.key === "Escape") e.currentTarget.dataset.dismissed = "";
  };
  const reset = (e: { currentTarget: HTMLSpanElement }) => {
    delete e.currentTarget.dataset.dismissed;
  };
  return (
    <span className={cx("swn-tip", className)} data-placement={placement} onKeyDown={dismiss} onMouseLeave={reset} onBlur={reset}>
      {cloneElement(children, { "aria-describedby": id })}
      <span role="tooltip" id={id} className="swn-tip__bubble">
        {content}
      </span>
    </span>
  );
}
