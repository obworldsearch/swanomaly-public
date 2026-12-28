// Colours, type and spacing from the design tokens (§17.7): Ink (dark) and Paper (light), the same roles as the web wallet.
import { createContext, useContext } from "react";
import { Platform } from "react-native";

import { tokens as ink } from "@swanomaly/design-tokens/native/theme-ink.js";
import { tokens as paper } from "@swanomaly/design-tokens/native/theme-paper.js";

export type ThemeName = "ink" | "paper";
export type Palette = typeof ink.theme;

export const PALETTES: Record<ThemeName, Palette> = { ink: ink.theme, paper: paper.theme as Palette };

export const ThemeContext = createContext<Palette>(ink.theme);
export const usePalette = () => useContext(ThemeContext);

export const SPACE = { 4: 4, 8: 8, 12: 12, 16: 16, 20: 20, 24: 24, 32: 32, 48: 48 } as const;
/** Room at the sides of a screen, and the width it stops growing at. */
export const PAD = 20;
export const MAX_WIDTH = 720;
export const RADIUS = { sm: 8, md: 14, lg: 24 } as const;

// Space Grotesk and JetBrains Mono ship as web fonts for the browser preview; native builds use the platform fonts
// (San Francisco, Roboto, Menlo, monospace) until their TTF builds are bundled (ADR 0046).
export const DISPLAY = Platform.select({ web: "'Space Grotesk Variable', system-ui, sans-serif", default: undefined });
// Inter is not bundled in the app: the platform UI font carries the text, Space Grotesk the headings and figures.
export const UI = undefined;
export const MONO = Platform.select({ ios: "Menlo", android: "monospace", default: "'JetBrains Mono Variable', ui-monospace, monospace" });

/** The token palette plus the two status colours that stay readable as text on every surface. */
export function statusText(p: Palette, tone: "success" | "warning" | "danger" | "neutral"): string {
  return { success: p["proof-verified"], warning: p["proof-pending"], danger: p.danger, neutral: p["text-secondary"] }[tone];
}
