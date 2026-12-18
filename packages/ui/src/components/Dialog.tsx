"use client";
import { useEffect, useId, useRef, type MouseEvent, type ReactNode } from "react";
import { IconButton } from "./Button.tsx";
import { cx } from "./util.ts";

export interface DialogProps {
  open: boolean;
  /** Called when the dialog closes: Escape, the close button or a click on the scrim. */
  onClose: () => void;
  title: string;
  description?: ReactNode;
  children?: ReactNode;
  /** Actions, right-aligned. The primary action goes last. */
  footer?: ReactNode;
  id?: string;
  size?: "sm" | "md";
  /** Renders the panel inline and open, for documentation and visual tests. */
  preview?: boolean;
  className?: string;
}

/** Native `<dialog>` shown with `showModal()`: the platform traps focus, makes the page inert, closes on
 * Escape and restores focus to the opener. */
export function Dialog({ open, onClose, title, description, children, footer, id, size = "md", preview = false, className }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const auto = useId();
  const base = id ?? auto;
  useEffect(() => {
    const el = ref.current;
    if (!el || preview) return;
    if (open && !el.open) el.showModal();
    if (!open && el.open) el.close();
  }, [open, preview]);
  const onScrimClick = (e: MouseEvent<HTMLDialogElement>) => {
    if (e.target === e.currentTarget) ref.current?.close();
  };
  return (
    <dialog
      ref={ref}
      id={base}
      open={preview || undefined}
      className={cx("swn-dialog", preview && "swn-dialog--inline", className)}
      data-size={size}
      aria-labelledby={`${base}-title`}
      aria-describedby={description ? `${base}-desc` : undefined}
      onClose={onClose}
      onClick={onScrimClick}
    >
      <div className="swn-dialog__panel">
        <header className="swn-dialog__header">
          <h2 className="swn-dialog__title" id={`${base}-title`}>{title}</h2>
          <IconButton label="Close dialog" icon="x" size="sm" data-swn-close="" onClick={() => ref.current?.close()} />
        </header>
        {description ? <p className="swn-dialog__desc" id={`${base}-desc`}>{description}</p> : null}
        {children ? <div className="swn-dialog__body">{children}</div> : null}
        {footer ? <footer className="swn-dialog__footer">{footer}</footer> : null}
      </div>
    </dialog>
  );
}
