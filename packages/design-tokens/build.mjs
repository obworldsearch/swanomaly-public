// Builds every platform from the one token source (§16.13). Run: pnpm --filter @swanomaly/design-tokens build
import { readdirSync, readFileSync } from "node:fs";
import StyleDictionary from "style-dictionary";

// Explicit file list, not a glob: with Node 26 Style Dictionary 5.8 matched NO file for "tokens/base/**/*.json", so every build
// silently wrote an empty base.css and tokens.js and the sites shipped without their colours. A missing file now fails the build.
const BASE = readdirSync("tokens/base").filter((f) => f.endsWith(".json")).sort().map((f) => `tokens/base/${f}`);
if (BASE.length < 4) throw new Error(`design tokens: expected the base token files, found ${BASE.length}`);
const TRANSFORMS = ["name/kebab", "cubicBezier/css"];
const value = (t) => t.$value ?? t.value;
const px = (v) => (typeof v === "string" && /^-?\d+(\.\d+)?px$/.test(v) ? Number(v.slice(0, -2)) : v);

// Tailwind v4 theme: CSS-first @theme block mapped to Tailwind namespaces.
StyleDictionary.registerFormat({
  name: "swanomaly/tailwind-theme",
  format: ({ dictionary }) => {
    const lines = [];
    for (const t of dictionary.allTokens) {
      const [head, ...rest] = t.path;
      const v = value(t);
      if (head === "color") lines.push(`  --color-${rest.join("-")}: ${v};`);
      else if (head === "font" && rest[0] === "family") lines.push(`  --font-${rest[1]}: ${v};`);
      else if (head === "font" && rest[0] === "size") lines.push(`  --text-${rest[1]}: ${v};`);
      else if (head === "font" && rest[0] === "fluid") lines.push(`  --text-fluid-${rest[1]}: ${v};`);
      else if (head === "font" && rest[0] === "line-height") lines.push(`  --leading-${rest[1]}: ${v};`);
      else if (head === "font" && rest[0] === "letter-spacing") lines.push(`  --tracking-${rest[1]}: ${v};`);
      else if (head === "space") lines.push(`  --spacing-${rest[0]}: ${v};`);
      else if (head === "radius") lines.push(`  --radius-${rest[0]}: ${v};`);
      else if (head === "motion" && rest[0] === "easing") lines.push(`  --ease-${rest[1]}: ${v};`);
      else if (head === "motion" && rest[0] === "duration") lines.push(`  --duration-${rest[1]}: ${v};`);
    }
    const semantic = ["bg", "surface", "raised", "hairline", "text", "text-secondary", "accent", "accent-text", "focus", "live", "success", "warning", "danger", "critical-action", "critical-action-text", "surface-hover", "selected", "control-border", "overlay", "scrim", "glow-accent", "glow-live", "proof-verified", "proof-replayed", "proof-pending", "proof-rejected", "proof-stale", "family-earth", "family-water", "family-space", "family-infra", "family-energy", "family-economy", "family-life", "family-science", "data-1", "data-2", "data-3", "data-4", "data-5", "data-6", "seq-1", "seq-2", "seq-3", "seq-4", "seq-5"];
    for (const s of semantic) lines.push(`  --color-${s}: var(--theme-${s});`);
    lines.push("  --shadow-overlay: var(--theme-shadow-overlay);");
    return `/* GENERATED from packages/design-tokens/tokens. Do not edit (§23.3). */\n@theme {\n${lines.join("\n")}\n}\n`;
  },
});

// React Native theme: nested object, px dimensions as numbers.
StyleDictionary.registerFormat({
  name: "swanomaly/react-native",
  format: ({ dictionary }) => {
    const out = {};
    for (const t of dictionary.allTokens) {
      let node = out;
      t.path.slice(0, -1).forEach((k) => (node = node[k] ??= {}));
      node[t.path.at(-1)] = px(value(t));
    }
    return `// GENERATED from packages/design-tokens/tokens. Do not edit (§23.3).\nexport const tokens = ${JSON.stringify(out, null, 2)};\n`;
  },
});

const base = new StyleDictionary({
  source: BASE,
  log: { verbosity: "silent" },
  platforms: {
    css: {
      transforms: TRANSFORMS,
      buildPath: "dist/css/",
      files: [{ destination: "base.css", format: "css/variables", options: { selector: ":root" } }],
    },
    tailwind: {
      transforms: TRANSFORMS,
      buildPath: "dist/tailwind/",
      files: [{ destination: "theme.css", format: "swanomaly/tailwind-theme" }],
    },
    js: {
      transforms: ["name/camel", "cubicBezier/css"],
      buildPath: "dist/js/",
      files: [
        { destination: "tokens.js", format: "javascript/es6" },
        { destination: "tokens.d.ts", format: "typescript/es6-declarations" },
      ],
    },
    native: {
      transforms: ["name/camel"],
      buildPath: "dist/native/",
      files: [{ destination: "theme.js", format: "swanomaly/react-native" }],
    },
  },
});
await base.buildAllPlatforms();

const THEMES = {
  ink: ':root, [data-theme="ink"]',
  paper: '[data-theme="paper"]',
  vault: '[data-theme="vault"]',
};
for (const [name, selector] of Object.entries(THEMES)) {
  const sd = new StyleDictionary({
    include: BASE,
    source: [`tokens/themes/${name}.json`],
    log: { verbosity: "silent" },
    platforms: {
      css: {
        transforms: TRANSFORMS,
        buildPath: "dist/css/",
        files: [
          {
            destination: `theme-${name}.css`,
            format: "css/variables",
            filter: (t) => t.path[0] === "theme",
            options: { selector, outputReferences: true },
          },
        ],
      },
      native: {
        transforms: ["name/camel"],
        buildPath: "dist/native/",
        files: [{ destination: `theme-${name}.js`, format: "swanomaly/react-native", filter: (t) => t.path[0] === "theme" }],
      },
    },
  });
  await sd.buildAllPlatforms();
}
console.log("design tokens built: css, tailwind, js, native");

// Guard: a build that wrote empty output must fail loudly (see the note on BASE).
if (!readFileSync("dist/css/base.css", "utf8").includes("--color-ink-950")) {
  throw new Error("design tokens: dist/css/base.css has no colour variables, the build produced empty output");
}
