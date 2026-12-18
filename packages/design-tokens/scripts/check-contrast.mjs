// WCAG 2.2 AA contrast check for every text/background pair of every theme (§16.3, §16.10).
// Dependency-free so it runs before `pnpm install`. Exit code 1 on any failure.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "tokens");
const base = JSON.parse(readFileSync(join(root, "base", "color.json"), "utf8"));

function lookup(path) {
  return path.split(".").reduce((node, key) => node?.[key], base);
}
function resolve(value) {
  const m = /^\{(.+)\}$/.exec(value);
  return m ? resolve(lookup(m[1]).$value) : value;
}
function channel(c) {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
}
function luminance(hex) {
  const n = parseInt(hex.slice(1), 16);
  return 0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255);
}
export function contrast(a, b) {
  const [l1, l2] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (l1 + 0.05) / (l2 + 0.05);
}

// [foreground, background, minimum ratio]: 4.5 for text, 3 for focus rings and UI parts.
const TEXT = 4.5;
const UI = 3;
const pairs = [];
for (const bg of ["bg", "surface", "raised"]) {
  for (const fg of ["text", "text-secondary", "accent-text", "success", "warning", "danger"]) pairs.push([fg, bg, TEXT]);
  pairs.push(["focus", bg, UI]);
}
pairs.push(["critical-action-text", "critical-action", TEXT]);
// Premium direction, phase 1: control borders (WCAG 1.4.11), proof states (text and icon), chart series and science families.
for (const bg of ["bg", "surface", "raised", "overlay"]) pairs.push(["control-border", bg, UI]);
for (const bg of ["bg", "surface", "raised", "overlay"]) {
  for (const fg of ["text", "text-secondary", "proof-verified", "proof-replayed", "proof-pending", "proof-rejected"]) pairs.push([fg, bg, TEXT]);
  for (let i = 1; i <= 6; i++) pairs.push([`data-${i}`, bg, UI]);
  for (const f of ["earth", "water", "space", "infra", "energy", "economy", "life", "science"]) pairs.push([`family-${f}`, bg, UI]);
}
for (const fg of ["text", "text-secondary"]) for (const bg of ["surface-hover", "selected"]) pairs.push([fg, bg, TEXT]);

let failures = 0;
for (const theme of ["ink", "paper", "vault"]) {
  const t = JSON.parse(readFileSync(join(root, "themes", `${theme}.json`), "utf8")).theme;
  for (const [fg, bg, min] of pairs) {
    const a = resolve(t[fg].$value);
    const b = resolve(t[bg].$value);
    const ratio = contrast(a, b);
    const ok = ratio >= min;
    if (!ok) failures++;
    console.log(`${ok ? "pass" : "FAIL"}  ${theme.padEnd(9)} ${fg.padEnd(21)} on ${bg.padEnd(16)} ${ratio.toFixed(2)}:1 (min ${min})`);
  }
}
// Spec base pairs reported for information (§16.3): the raw status colours on Paper.
for (const name of ["success", "warning", "danger"]) {
  const r = contrast(resolve(`{color.status.${name}}`), resolve("{color.paper.50}"));
  console.log(`info  spec status ${name} on paper-50: ${r.toFixed(2)}:1`);
}
console.log(`info  signal-500 on paper-50: ${contrast("#FF4A1C", "#F6F5F1").toFixed(2)}:1`);
if (failures > 0) {
  console.error(`${failures} contrast failure(s)`);
  process.exit(1);
}
