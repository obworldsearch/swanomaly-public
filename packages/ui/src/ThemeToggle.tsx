"use client";
// Dark (Ink) and light (Paper) themes (§17.1); the choice is kept in this browser only.
import { useEffect, useState } from "react";

export function ThemeToggle() {
  const [theme, setTheme] = useState<"ink" | "paper">("ink");
  useEffect(() => {
    setTheme(document.documentElement.dataset.theme === "paper" ? "paper" : "ink");
  }, []);
  const next = theme === "ink" ? "paper" : "ink";
  return (
    <button
      type="button"
      onClick={() => {
        document.documentElement.dataset.theme = next;
        try {
          localStorage.setItem("theme", next);
        } catch {
          // storage blocked: the theme still applies to this page
        }
        setTheme(next);
      }}
      className="rounded-sm border border-hairline px-8 py-4 text-14"
      aria-label={`Switch to the ${next === "ink" ? "dark" : "light"} theme`}
    >
      {theme === "ink" ? "Light" : "Dark"}
    </button>
  );
}
