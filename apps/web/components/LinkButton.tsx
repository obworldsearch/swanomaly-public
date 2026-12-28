// A link that looks like a button. Server component.
import Link from "next/link";
import type { ReactNode } from "react";

export function LinkButton({ href, children, variant = "secondary", external = false }: { href: string; children: ReactNode; variant?: "primary" | "secondary"; /** A link to another app of the project: a plain anchor. */ external?: boolean }) {
  const cls = variant === "primary" ? "v-btn is-primary" : "v-btn";
  return external ? (
    <a href={href} className={cls}>
      {children}
    </a>
  ) : (
    <Link href={href} className={cls}>
      {children}
    </Link>
  );
}
