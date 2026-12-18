"use client";
// Dark (Ink) and light (Paper): the choice is kept in this browser only; the theme script in the head applies it before paint.
import { useEffect, useState } from "react";

export type Theme = "ink" | "paper";
const EVENT = "swanomaly-theme";

export function useTheme(): [Theme, (t: Theme) => void] {
  const [theme, setTheme] = useState<Theme>("ink");
  useEffect(() => {
    const read = () => setTheme(document.documentElement.dataset.theme === "paper" ? "paper" : "ink");
    read();
    window.addEventListener(EVENT, read);
    return () => window.removeEventListener(EVENT, read);
  }, []);
  const set = (t: Theme) => {
    document.documentElement.dataset.theme = t;
    try {
      localStorage.setItem("theme", t);
    } catch {
      // storage blocked: the theme still applies to this page
    }
    window.dispatchEvent(new Event(EVENT));
  };
  return [theme, set];
}
