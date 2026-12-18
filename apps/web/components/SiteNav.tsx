"use client";
// The header's navigation. Wide screens: the main links, a "More" menu, the theme switch and one primary
// call to action. Narrow screens: one button opens a full-width panel with every link and the call to
// action. Keyboard: the panel takes focus when it opens, Escape closes it and returns focus to its button,
// and so does leaving it with Tab or clicking outside; a route change closes it too. The panel locks the
// page behind it while open. Without script the same links are in the footer.
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

export interface Item {
  href: string;
  label: string;
  /** Absolute address of another app of the project, when the link leaves the website. */
  to?: string;
}

function isCurrent(path: string, href: string): boolean {
  return href === "/" ? path === "/" : path === href || path.startsWith(`${href}/`);
}

function Entry({ item, path, className }: { item: Item; path: string; className?: string }) {
  const current = !item.to && isCurrent(path, item.href);
  const cls = `${className ?? ""}${current ? " is-current" : ""}`;
  if (item.to) {
    return (
      <a href={item.to} className={cls}>
        {item.label}
        <svg className="ext" viewBox="0 0 24 24" width="12" height="12" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <path d="M14 4h6v6m0-6-9 9" />
        </svg>
        <span className="sr-only"> (another Swanomaly app)</span>
      </a>
    );
  }
  return (
    <Link href={item.href} className={cls} aria-current={current ? "page" : undefined}>
      {item.label}
    </Link>
  );
}

export function SiteNav({ main, more, cta, children }: { main: Item[]; more: Item[]; cta: { href: string; label: string }; children?: ReactNode }) {
  const path = usePathname();
  const [open, setOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const panelId = useId();
  const moreId = useId();
  const menuButton = useRef<HTMLButtonElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setOpen(false);
    setMoreOpen(false);
  }, [path]);

  // The panel takes focus when it opens and holds the page still behind it.
  useEffect(() => {
    document.documentElement.classList.toggle("menu-open", open);
    if (open) panel.current?.querySelector<HTMLElement>("a")?.focus();
    return () => document.documentElement.classList.remove("menu-open");
  }, [open]);

  useEffect(() => {
    if (!open && !moreOpen) return;
    const close = (restore: boolean) => {
      if (restore) (open ? menuButton.current : moreButton.current)?.focus();
      setOpen(false);
      setMoreOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close(true);
    };
    const onPointer = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) close(false);
    };
    const onFocus = (e: FocusEvent) => {
      if (root.current && e.target instanceof Node && !root.current.contains(e.target)) close(false);
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("focusin", onFocus);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("focusin", onFocus);
    };
  }, [open, moreOpen]);

  const moreCurrent = more.some((m) => isCurrent(path, m.href));

  return (
    <div ref={root} className="site-nav">
      <nav aria-label="Main" className="nav-desktop">
        {main.map((item) => (
          <Entry key={item.href} item={item} path={path} className="nav-link" />
        ))}
        <div className="nav-more">
          <button
            ref={moreButton}
            type="button"
            className={`nav-link${moreCurrent ? " is-current" : ""}`}
            aria-expanded={moreOpen}
            aria-controls={moreOpen ? moreId : undefined}
            onClick={() => setMoreOpen((v) => !v)}
          >
            More
            <svg className="chev" viewBox="0 0 24 24" width="12" height="12" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <path d="m6 9 6 6 6-6" />
            </svg>
          </button>
          {moreOpen ? (
            <ul id={moreId} className="nav-pop" role="list">
              {more.map((item) => (
                <li key={item.href}>
                  <Entry item={item} path={path} className="nav-pop-link" />
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      </nav>

      <div className="nav-actions">
        {children}
        <Link href={cta.href} className="swn-btn nav-cta" data-variant="primary" data-size="md">
          {cta.label}
        </Link>
        <button
          ref={menuButton}
          type="button"
          className="menu-button"
          aria-expanded={open}
          aria-controls={open ? panelId : undefined}
          onClick={() => setOpen((v) => !v)}
        >
          <span className="sr-only">{open ? "Close menu" : "Open menu"}</span>
          <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
            {open ? <path d="M6 6l12 12M18 6L6 18" /> : <path d="M4 8h16M4 16h16" />}
          </svg>
        </button>
      </div>

      {open ? (
        <div ref={panel} id={panelId} className="menu-panel">
          <nav aria-label="Menu">
            <ul role="list" className="menu-list">
              {main.map((item) => (
                <li key={item.href}>
                  <Entry item={item} path={path} className="menu-link" />
                </li>
              ))}
            </ul>
            <p className="menu-title">More</p>
            <ul role="list" className="menu-list menu-more">
              {more.map((item) => (
                <li key={item.href}>
                  <Entry item={item} path={path} className="menu-link is-minor" />
                </li>
              ))}
            </ul>
          </nav>
          <Link href={cta.href} className="swn-btn" data-variant="primary" data-size="lg" data-full="">
            {cta.label}
          </Link>
        </div>
      ) : null}
    </div>
  );
}
