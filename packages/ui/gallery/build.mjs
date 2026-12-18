// Builds the static component gallery: gallery/dist/index.html plus the three self-hosted fonts.
//
//   node packages/ui/gallery/build.mjs        (from the repo root, inside the dev image)
//
// Server-renders every component with react-dom/server, inlines the design-token CSS, components.css and the
// gallery layout, and links the Fontsource variable fonts (SIL OFL) copied next to the page. No bundler and
// no download: .tsx is compiled by a loader hook (registerHooks) with the TypeScript compiler already in devDependencies, and
// react-dom is taken from the pnpm store, where it is already installed for the apps.
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createRequire, registerHooks } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const UI = join(HERE, "..");
const ROOT = join(UI, "..", "..");
const OUT = join(HERE, "dist");

const requireUi = createRequire(join(UI, "package.json"));

// react-dom: prefer the package's own resolution, else the pnpm store entry that matches the react version.
function loadReactDomServer() {
  try {
    return requireUi("react-dom/server");
  } catch {
    const v = JSON.parse(readFileSync(requireUi.resolve("react/package.json"), "utf8")).version;
    const store = join(ROOT, "node_modules", ".pnpm");
    const dir = readdirSync(store).find((d) => d.startsWith(`react-dom@${v}_react@${v}`));
    if (!dir) throw new Error(`react-dom ${v} is not installed offline (looked in node_modules/.pnpm); run pnpm install first`);
    return createRequire(join(store, dir, "node_modules", "x.js"))("react-dom/server");
  }
}

// .tsx loader: Node strips types from .ts by itself but does not transform JSX, so compile .tsx with the
// TypeScript compiler that is already a devDependency.
const ts = requireUi("typescript");
registerHooks({
  load(url, context, nextLoad) {
    if (!url.endsWith(".tsx")) return nextLoad(url, context);
    const file = fileURLToPath(url);
    const { outputText } = ts.transpileModule(readFileSync(file, "utf8"), {
      fileName: file,
      compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2023 },
    });
    return { format: "module", source: outputText, shortCircuit: true };
  },
});
const { renderToStaticMarkup } = loadReactDomServer();
const { Gallery } = await import("./Gallery.tsx");
const body = renderToStaticMarkup(Gallery());

const tokens = join(ROOT, "packages", "design-tokens", "dist", "css");
for (const f of ["base.css", "theme-ink.css", "theme-paper.css", "theme-vault.css"]) {
  if (!existsSync(join(tokens, f))) throw new Error(`missing ${f}: build the design tokens first (pnpm --filter @swanomaly/design-tokens build)`);
}

// Fonts: the Latin variable subsets used by the tokens, copied next to the page.
const FONTS = [
  ["Space Grotesk Variable", "space-grotesk", "300 700"],
  ["Inter Variable", "inter", "100 900"],
  ["JetBrains Mono Variable", "jetbrains-mono", "100 800"],
];
mkdirSync(join(OUT, "fonts"), { recursive: true });
let fontCss = "";
for (const [family, pkg, weight] of FONTS) {
  const file = `${pkg}-latin-wght-normal.woff2`;
  const src = join(dirname(requireUi.resolve(`@fontsource-variable/${pkg}/package.json`)), "files", file);
  copyFileSync(src, join(OUT, "fonts", file));
  fontCss += `@font-face{font-family:'${family}';font-style:normal;font-display:swap;font-weight:${weight};src:url(./fonts/${file}) format('woff2-variations');unicode-range:U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD;}\n`;
}

const read = (...p) => readFileSync(join(...p), "utf8");
const css = [
  fontCss,
  ...["base.css", "theme-ink.css", "theme-paper.css", "theme-vault.css"].map((f) => read(tokens, f)),
  read(UI, "src", "components", "components.css"),
  read(HERE, "gallery.css"),
].join("\n");

// The theme is set before first paint: ?theme=paper, else the stored choice, else ink.
const boot = `(function(){try{var p=new URLSearchParams(location.search).get("theme");var s=localStorage.getItem("swn-gallery-theme");var t=p||s||"ink";if(["ink","paper","vault"].indexOf(t)<0)t="ink";document.documentElement.setAttribute("data-theme",t);}catch(e){}})();`;

const html = `<!doctype html>
<html lang="en" data-theme="ink">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Swanomaly components</title>
<meta name="color-scheme" content="dark light">
<script>${boot}</script>
<style>
${css}
</style>
</head>
<body>
${body}
<script>
${read(HERE, "enhance.js")}
</script>
</body>
</html>
`;
mkdirSync(OUT, { recursive: true });
writeFileSync(join(OUT, "index.html"), html);
console.log(`gallery: ${join(OUT, "index.html")} (${(html.length / 1024).toFixed(0)} KiB, ${body.length} bytes of markup)`);
