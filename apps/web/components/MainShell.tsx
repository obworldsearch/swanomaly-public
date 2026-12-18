"use client";
// The page's <main>. Every page runs edge to edge (its bands set their own width); only the long legal texts
// sit in a padded reading column. Focusable by script so the skip link and route changes can move focus here.
import { usePathname } from "next/navigation";
import type { ReactNode } from "react";

export function MainShell({ children }: { children: ReactNode }) {
  const path = usePathname();
  return (
    <main id="main" tabIndex={-1} className={path.startsWith("/legal/") ? "main-page" : "main-bleed"}>
      {children}
    </main>
  );
}
