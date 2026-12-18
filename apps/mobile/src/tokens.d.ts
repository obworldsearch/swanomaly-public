// Types of the generated native theme files (packages/design-tokens/dist/native).
type ThemeKey =
  | "bg"
  | "surface"
  | "raised"
  | "hairline"
  | "text"
  | "text-secondary"
  | "accent"
  | "accent-text"
  | "focus"
  | "live"
  | "success"
  | "warning"
  | "danger"
  | "critical-action"
  | "critical-action-text"
  | "surface-hover"
  | "selected"
  | "control-border"
  | "overlay"
  | "scrim"
  | "glow-accent"
  | "glow-live"
  | "proof-verified"
  | "proof-replayed"
  | "proof-pending"
  | "proof-rejected"
  | "proof-stale";
interface SwanomalyNativeTheme {
  tokens: { theme: Record<ThemeKey, string> };
}
declare module "@swanomaly/design-tokens/native/theme-ink.js" {
  export const tokens: SwanomalyNativeTheme["tokens"];
}
declare module "@swanomaly/design-tokens/native/theme-paper.js" {
  export const tokens: SwanomalyNativeTheme["tokens"];
}
