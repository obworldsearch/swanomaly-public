"use client";
import { IconButton } from "@swanomaly/ui/components";

import { useTheme } from "../lib/theme.ts";

/** Switches between the dark and the light theme; the icon shows the theme it switches to. */
export function ThemeButton() {
  const [theme, set] = useTheme();
  const next = theme === "ink" ? "paper" : "ink";
  return <IconButton label={`Switch to the ${next === "ink" ? "dark" : "light"} theme`} icon={theme === "ink" ? "sun" : "moon"} onClick={() => set(next)} />;
}
