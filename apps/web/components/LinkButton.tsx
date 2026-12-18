// A link that looks like a design-system button (the `swn-btn` styles of @swanomaly/ui). Server component;
// the magnetic variant is the one small client component that leans toward the pointer.
import Link from "next/link";
import type { ReactNode } from "react";

import { MagneticLink } from "./Magnetic";

export function LinkButton({
  href,
  children,
  variant = "secondary",
  size = "lg",
  magnetic = false,
  external = false,
  arrow = false,
}: {
  href: string;
  children: ReactNode;
  variant?: "primary" | "secondary" | "ghost";
  size?: "md" | "lg";
  magnetic?: boolean;
  /** A link to another app of the project: a plain anchor. */
  external?: boolean;
  arrow?: boolean;
}) {
  const content = (
    <>
      <span className="swn-btn__label">{children}</span>
      {arrow ? (
        <svg className="swn-icon" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M4.5 12h15m-6-6 6 6-6 6" />
        </svg>
      ) : null}
    </>
  );
  const common = { className: `swn-btn${magnetic ? " is-magnetic" : ""}`, "data-variant": variant, "data-size": size } as const;
  if (external) return <a href={href} {...common}>{content}</a>;
  return magnetic ? (
    <MagneticLink href={href} {...common}>
      {content}
    </MagneticLink>
  ) : (
    <Link href={href} {...common}>
      {content}
    </Link>
  );
}
