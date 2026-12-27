"use client";
// The main navigation: the current section is marked for everyone (a line under it) and for assistive technology.
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useRef } from "react";

const LINKS = [
  { href: "/", label: "Overview", match: (p: string) => p === "/" },
  { href: "/blocks", label: "Blocks", match: (p: string) => p.startsWith("/blocks") || p.startsWith("/block/") },
  { href: "/tables", label: "Tables", match: (p: string) => p.startsWith("/tables") },
  { href: "/network", label: "Network", match: (p: string) => p.startsWith("/network") },
  { href: "/miners", label: "Miners", match: (p: string) => p.startsWith("/miners") },
  { href: "/supply", label: "Supply", match: (p: string) => p.startsWith("/supply") },
  { href: "/ai", label: "AI", match: (p: string) => p.startsWith("/ai") },
  { href: "/discoveries", label: "Discoveries", match: (p: string) => p.startsWith("/discoveries") },
] as const;

export function ExNav({ discovery }: { discovery: string }) {
  const path = usePathname() ?? "/";
  const nav = useRef<HTMLElement>(null);
  // On a narrow screen the bar scrolls sideways: the current section is brought into view.
  useEffect(() => {
    const bar = nav.current;
    const here = bar?.querySelector<HTMLElement>("[aria-current=\"page\"]");
    if (bar && here) bar.scrollLeft = here.offsetLeft - bar.offsetLeft - (bar.clientWidth - here.offsetWidth) / 2;
  }, [path]);
  return (
    <nav aria-label="Main" className="ex-nav" ref={nav}>
      {LINKS.map((l) => (
        <Link key={l.href} href={l.href} aria-current={l.match(path) ? "page" : undefined}>
          {l.label}
        </Link>
      ))}
      {/* Another app of the project: the scientific Discovery Explorer. */}
      <a href={discovery}>Science ↗</a>
    </nav>
  );
}
