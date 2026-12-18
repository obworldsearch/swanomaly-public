"use client";
// Dark (ink) and light (paper) theme switch of the header: one icon button, the choice kept in this
// browser only (the same key the theme script reads before paint). Where the View Transitions API
// exists, the page cross-fades between the themes; reduced motion switches at once.
import { useEffect, useState } from "react";

type Theme = "ink" | "paper";
type Doc = Document & { startViewTransition?: (update: () => void) => unknown };

export function ThemeSwitch() {
  const [theme, setTheme] = useState<Theme | null>(null);
  useEffect(() => {
    setTheme(document.documentElement.dataset.theme === "paper" ? "paper" : "ink");
  }, []);
  const next: Theme = theme === "paper" ? "ink" : "paper";
  const apply = () => {
    document.documentElement.dataset.theme = next;
    try {
      localStorage.setItem("theme", next);
    } catch {
      // storage blocked: the theme still applies to this page
    }
    setTheme(next);
  };
  const toggle = () => {
    const doc = document as Doc;
    if (doc.startViewTransition && !matchMedia("(prefers-reduced-motion: reduce)").matches) doc.startViewTransition(apply);
    else apply();
  };
  return (
    <button
      type="button"
      className="theme-switch"
      onClick={toggle}
      aria-label={theme === null ? "Switch colour theme" : `Switch to the ${next === "ink" ? "dark" : "light"} theme`}
    >
      <svg className="ts-sun" viewBox="0 0 24 24" width="18" height="18" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="12" cy="12" r="3.8" />
        <path d="M12 3v2m0 14v2M3 12h2m14 0h2M5.6 5.6 7 7m10 10 1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4" />
      </svg>
      <svg className="ts-moon" viewBox="0 0 24 24" width="18" height="18" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
        <path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z" />
      </svg>
    </button>
  );
}
