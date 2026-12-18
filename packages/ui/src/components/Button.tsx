import type { ButtonHTMLAttributes, MouseEvent } from "react";
import { Icon, type IconName } from "./icons.tsx";
import { cx, type ForcedState } from "./util.ts";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "critical";
export type ControlSize = "sm" | "md" | "lg";

interface Common {
  variant?: ButtonVariant;
  size?: ControlSize;
  /** Freezes a state for documentation and visual tests. */
  "data-force"?: ForcedState;
}

export interface ButtonProps extends Common, ButtonHTMLAttributes<HTMLButtonElement> {
  /** Shows a spinner and ignores clicks; the button keeps its width and its place in the tab order. */
  loading?: boolean;
  iconStart?: IconName;
  iconEnd?: IconName;
  fullWidth?: boolean;
}

const ICON_PX = { sm: 16, md: 16, lg: 20 } as const;

export function Button({
  variant = "secondary",
  size = "md",
  loading = false,
  iconStart,
  iconEnd,
  fullWidth = false,
  className,
  type = "button",
  onClick,
  children,
  ...rest
}: ButtonProps) {
  const px = ICON_PX[size];
  const guard = (e: MouseEvent<HTMLButtonElement>) => {
    if (loading) e.preventDefault();
    else onClick?.(e);
  };
  return (
    <button
      {...rest}
      type={type}
      className={cx("swn-btn", className)}
      data-variant={variant}
      data-size={size}
      data-loading={loading || undefined}
      data-full={fullWidth || undefined}
      aria-busy={loading || undefined}
      aria-disabled={loading || undefined}
      onClick={guard}
    >
      {loading ? <Icon name="loader" size={px} className="swn-spin" /> : iconStart ? <Icon name={iconStart} size={px} /> : null}
      <span className="swn-btn__label">{children}</span>
      {iconEnd && !loading ? <Icon name={iconEnd} size={px} /> : null}
    </button>
  );
}

export interface IconButtonProps extends Common, Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children" | "aria-label"> {
  /** What the button does: its accessible name (required, there is no visible text). */
  label: string;
  icon: IconName;
  /** For toggles (for example "Show hidden values"). */
  pressed?: boolean;
  loading?: boolean;
}

export function IconButton({ label, icon, variant = "ghost", size = "md", pressed, loading = false, className, type = "button", onClick, ...rest }: IconButtonProps) {
  return (
    <button
      {...rest}
      type={type}
      className={cx("swn-btn swn-btn--icon", className)}
      data-variant={variant}
      data-size={size}
      data-loading={loading || undefined}
      aria-label={label}
      aria-pressed={pressed}
      aria-busy={loading || undefined}
      aria-disabled={loading || undefined}
      onClick={(e) => (loading ? e.preventDefault() : onClick?.(e))}
    >
      <Icon name={loading ? "loader" : icon} size={size === "lg" ? 20 : 16} className={loading ? "swn-spin" : undefined} />
    </button>
  );
}
