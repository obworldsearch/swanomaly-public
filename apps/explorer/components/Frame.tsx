"use client";
// The frame around every page: the canvas of the 3D scenes, the bar at the top and, on a phone, the tabs at the bottom. It stays in
// place while the pages change, so the particles of one page become those of the next.
import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { type ReactNode, useCallback, useEffect, useState } from "react";

import { StageRoot } from "@swanomaly/ui/stage";

import { SECTIONS, sectionOf } from "@/lib/nav";

export function Frame({ children }: { children: ReactNode }) {
  const router = useRouter();
  const go = useCallback((href: string) => router.push(href), [router]);
  return <StageRoot navigate={go}>{children}</StageRoot>;
}

export function TopBar({ brand, side }: { brand: ReactNode; side: ReactNode }) {
  const here = sectionOf(usePathname() ?? "/");
  const [solid, setSolid] = useState(false);
  useEffect(() => {
    const look = () => setSolid(scrollY > 40);
    look();
    addEventListener("scroll", look, { passive: true });
    return () => removeEventListener("scroll", look);
  }, []);
  return (
    <header className="v-top" data-theme="ink">
      <div className={solid ? "v-bar is-solid" : "v-bar"}>
        {brand}
        <nav className="v-bar__nav" aria-label="Main">
          {SECTIONS.map((s) => (
            <Link key={s.href} href={s.href} aria-current={here === s.href ? "page" : undefined}>
              {s.label}
            </Link>
          ))}
        </nav>
        <div className="v-bar__side">{side}</div>
      </div>
    </header>
  );
}

export function Dock() {
  const here = sectionOf(usePathname() ?? "/");
  return (
    <nav className="v-dock" aria-label="Main" data-theme="ink">
      {SECTIONS.map((s) => (
        <Link key={s.href} href={s.href} aria-current={here === s.href ? "page" : undefined}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d={s.icon} />
          </svg>
          {s.label}
        </Link>
      ))}
    </nav>
  );
}
