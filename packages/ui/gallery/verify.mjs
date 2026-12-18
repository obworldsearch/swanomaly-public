// Verifies the built gallery in Chromium: axe on every theme, a keyboard walk of the interactive
// components, a reduced-motion check and per-section screenshots.
//
//   node packages/ui/gallery/verify.mjs [--shots]        (inside the dev image, after build.mjs)
//
// Chromium and the two libraries come from tools/acceptance (already installed there); nothing is downloaded.
import { mkdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ACC = join(HERE, "..", "..", "..", "tools", "acceptance");
const req = createRequire(join(ACC, "package.json"));
const { chromium } = req("playwright-core");
const AXE = readFileSync(req.resolve("axe-core/axe.min.js"), "utf8");
const PAGE = pathToFileURL(join(HERE, "dist", "index.html")).href;
const SHOTS = join(HERE, "dist", "shots");
const shots = process.argv.includes("--shots");
if (shots) mkdirSync(SHOTS, { recursive: true });

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH ?? "/usr/bin/chromium", args: ["--no-sandbox"] });
let failures = 0;
const fail = (m) => { failures++; console.log(`FAIL  ${m}`); };
const ok = (m) => console.log(`ok    ${m}`);

async function open(theme, opts = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion: opts.reduced ? "reduce" : "no-preference", permissions: ["clipboard-read", "clipboard-write"] });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(`${PAGE}?theme=${theme}`);
  await page.evaluate(() => document.fonts.ready);
  return { page, ctx, errors };
}

/* 1. axe on the three themes (all rules: WCAG 2.0 to 2.2 A and AA, best practice). */
for (const theme of ["ink", "paper", "vault"]) {
  const { page, ctx, errors } = await open(theme);
  await page.addScriptTag({ content: AXE });
  const res = await page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
    return { violations: r.violations.map((v) => ({ id: v.id, impact: v.impact, nodes: v.nodes.slice(0, 4).map((n) => n.target.join(" ") + " :: " + (n.any[0]?.message ?? n.failureSummary ?? "").slice(0, 160)) })), passes: r.passes.length, incomplete: r.incomplete.map((i) => `${i.id} (${i.nodes.length}: ${i.nodes.slice(0, 2).map((n) => n.target.join(" ")).join(" | ")})`) };
  });
  if (res.violations.length === 0) ok(`axe ${theme}: 0 violations, ${res.passes} rules passed${res.incomplete.length ? `, needs review: ${res.incomplete.join(", ")}` : ""}`);
  else for (const v of res.violations) fail(`axe ${theme}: ${v.id} (${v.impact})\n        ${v.nodes.join("\n        ")}`);
  if (errors.length) fail(`${theme}: console errors ${errors.join(" | ")}`);
  if (shots) {
    await page.addStyleTag({ content: ".g-top{position:static!important}" });
    const ids = await page.$$eval("section.g-section", (s) => s.map((x) => x.id));
    for (const id of ids) {
      const el = await page.$(`#${id}`);
      await el.screenshot({ path: join(SHOTS, `${theme}-${id}.png`), animations: "disabled" });
    }
    await page.screenshot({ path: join(SHOTS, `${theme}-top.png`), animations: "disabled" });
    await page.evaluate(() => document.getElementById("dlg-live").scrollIntoView({ block: "center" }));
    await page.click('[data-swn-open="dlg-live"]');
    await page.waitForTimeout(450);
    await page.screenshot({ path: join(SHOTS, `${theme}-modal.png`) });
    await page.keyboard.press("Escape");
  }
  await ctx.close();
}

/* 2. Keyboard walk (ink). */
{
  const { page, ctx } = await open("ink");
  const info = () => page.evaluate(() => {
    const e = document.activeElement;
    if (!e || e === document.body) return null;
    const cs = getComputedStyle(e);
    const r = e.getBoundingClientRect();
    const own = cs.outlineStyle !== "none" && parseFloat(cs.outlineWidth) >= 2;
    const wrap = e.closest(".swn-control, .swn-toggle, .swn-segmented");
    let ring = own;
    if (!own && wrap) {
      const target = e.classList.contains("swn-native") ? (e.closest(".swn-toggle") ? e.closest(".swn-toggle").querySelector(".swn-switch__track, .swn-check__mark") : e.nextElementSibling) : wrap;
      if (target) { const t = getComputedStyle(target); ring = t.outlineStyle !== "none" && parseFloat(t.outlineWidth) >= 2; }
    }
    return { tag: e.tagName.toLowerCase(), cls: e.className && e.className.baseVal === undefined ? String(e.className).slice(0, 30) : "", name: (e.getAttribute("aria-label") || e.textContent || "").trim().slice(0, 30), ring, w: Math.round(r.width), h: Math.round(r.height), disabled: e.disabled };
  });
  let stops = 0, noRing = [], small = [];
  const seen = new Set();
  for (let i = 0; i < 400; i++) {
    await page.keyboard.press("Tab");
    const d = await info();
    if (!d) break;
    const key = `${d.tag}.${d.cls}.${d.name}.${i}`;
    seen.add(key);
    stops++;
    if (!d.ring) noRing.push(`${d.tag}.${d.cls} "${d.name}"`);
    const isNative = /swn-native/.test(d.cls);
    if ((d.w < 24 || d.h < 24) && !isNative) small.push(`${d.tag}.${d.cls} "${d.name}" ${d.w}x${d.h}`);
    const atStart = await page.evaluate(() => document.activeElement && document.activeElement.classList.contains("g-skip"));
    if (i > 5 && atStart) break;
  }
  ok(`keyboard walk: ${stops} tab stops`);
  if (noRing.length) fail(`focus ring missing on ${noRing.length}: ${noRing.slice(0, 8).join("; ")}`); else ok("every tab stop shows a 2 px focus ring");
  if (small.length) fail(`targets under 24 px: ${small.slice(0, 8).join("; ")}`); else ok("every tab stop is at least 24 x 24 px");
  await ctx.close();
}

/* 3. Behaviour: tabs, segmented, switch, table, tooltip, dialog, copy. */
{
  const { page, ctx } = await open("ink");
  // Tabs: arrow keys select and move focus.
  await page.focus('#tabs [role="tab"][aria-selected="true"]');
  await page.keyboard.press("ArrowRight");
  let t = await page.evaluate(() => ({ sel: document.activeElement.getAttribute("aria-selected"), text: document.activeElement.textContent, panel: !document.getElementById(document.activeElement.getAttribute("aria-controls")).hidden }));
  t.sel === "true" && /Transactions/.test(t.text) && t.panel ? ok("tabs: ArrowRight selects and focuses the next tab, its panel shows") : fail(`tabs ArrowRight ${JSON.stringify(t)}`);
  await page.keyboard.press("End");
  t = await page.evaluate(() => document.activeElement.textContent);
  /Proof/.test(t) ? ok("tabs: End goes to the last enabled tab (the disabled one is skipped)") : fail(`tabs End -> ${t}`);
  // Segmented: native radios.
  await page.focus('#toggles fieldset input[value="24h"]');
  await page.keyboard.press("ArrowRight");
  const seg = await page.evaluate(() => document.activeElement.value + ":" + document.activeElement.checked);
  seg === "7d:true" ? ok("segmented: ArrowRight selects the next option") : fail(`segmented -> ${seg}`);
  // Switch: Space.
  await page.focus('#toggles input[role="switch"]');
  const before = await page.evaluate(() => document.activeElement.checked);
  await page.keyboard.press("Space");
  const after = await page.evaluate(() => document.activeElement.checked);
  before !== after ? ok("switch: Space toggles") : fail("switch did not toggle");
  // Table: roving focus, Enter selects, header sort.
  await page.focus('#table tbody tr[tabindex="0"]');
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  const row = await page.evaluate(() => ({ sel: document.activeElement.getAttribute("aria-selected"), h: document.activeElement.dataset.row }));
  row.sel === "true" ? ok(`table: ArrowDown moves to the next row, Enter selects it (${row.h})`) : fail(`table row ${JSON.stringify(row)}`);
  const sortBefore = await page.evaluate(() => document.querySelector("#table th").getAttribute("aria-sort"));
  await page.click('#table th:first-child .swn-th-sort');
  await page.click('#table th:first-child .swn-th-sort');
  const sort = await page.evaluate(() => ({ s: document.querySelector("#table th").getAttribute("aria-sort"), first: document.querySelector("#table tbody tr").dataset.row }));
  sortBefore === "descending" && sort.s === "ascending" && sort.first === "184297" ? ok("table: header click cycles aria-sort (descending, none, ascending) and reorders the rows") : fail(`table sort ${sortBefore} -> ${JSON.stringify(sort)}`);
  // Tooltip: focus shows, Escape hides.
  await page.focus('#overlays .swn-tip button[aria-label="Copy address"]');
  const shown = await page.evaluate(() => getComputedStyle(document.querySelector("#overlays .swn-tip .swn-tip__bubble")).visibility);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(250);
  const hidden = await page.evaluate(() => getComputedStyle(document.querySelector("#overlays .swn-tip .swn-tip__bubble")).visibility);
  shown === "visible" && hidden === "hidden" ? ok("tooltip: shown on focus, dismissed with Escape") : fail(`tooltip ${shown} -> ${hidden}`);
  // Dialog: opens modal, focus moves inside, Escape closes and focus returns to the opener.
  await page.focus('[data-swn-open="dlg-live"]');
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  const dlg = await page.evaluate(() => ({ open: document.getElementById("dlg-live").open, inside: document.getElementById("dlg-live").contains(document.activeElement), modal: document.getElementById("dlg-live").matches(":modal") }));
  dlg.open && dlg.inside && dlg.modal ? ok("dialog: opens modal, focus is inside") : fail(`dialog ${JSON.stringify(dlg)}`);
  for (let i = 0; i < 12; i++) await page.keyboard.press("Tab");
  const trapped = await page.evaluate(() => document.getElementById("dlg-live").contains(document.activeElement));
  trapped ? ok("dialog: Tab stays inside (focus trap by the platform)") : fail("dialog focus escaped");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
  const back = await page.evaluate(() => ({ open: document.getElementById("dlg-live").open, opener: document.activeElement.getAttribute("data-swn-open") }));
  !back.open && back.opener === "dlg-live" ? ok("dialog: Escape closes, focus returns to the opener") : fail(`dialog close ${JSON.stringify(back)}`);
  // Copy: confirmation text and live region.
  const btn = await page.$('#chain .swn-hash__copy');
  await btn.focus();
  await page.keyboard.press("Enter");
  await page.waitForTimeout(150);
  const copy = await page.evaluate(async () => { const w = document.querySelector("#chain .swn-hash"); return { state: w.dataset.copyState, live: w.querySelector('[role="status"] .swn-sr').textContent, clip: (await navigator.clipboard.readText()).length, name: w.querySelector(".swn-hash__copy").getAttribute("aria-label").length }; });
  copy.state === "copied" && /copied to clipboard/.test(copy.live) && copy.clip > 40 ? ok(`copy: state=copied, live region "${copy.live}", clipboard holds the ${copy.clip}-char value`) : fail(`copy ${JSON.stringify(copy)}`);
  await ctx.close();
}

/* 3b. No horizontal overflow of the page on small screens. */
for (const w of [320, 390, 768]) {
  const ctx = await browser.newContext({ viewport: { width: w, height: 800 } });
  const page = await ctx.newPage();
  await page.goto(`${PAGE}?theme=ink`);
  await page.evaluate(() => document.fonts.ready);
  const over = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  over <= 1 ? ok(`no horizontal overflow at ${w} px`) : fail(`horizontal overflow of ${over} px at ${w} px`);
  await ctx.close();
}

/* 4. Reduced motion: the pulse, spinner and skeleton stop. */
{
  const { page, ctx } = await open("ink", { reduced: true });
  const m = await page.evaluate(() => {
    const pulse = getComputedStyle(document.querySelector(".swn-live__dot"), "::after");
    const spin = getComputedStyle(document.querySelector(".swn-spin"));
    const sk = getComputedStyle(document.querySelector(".swn-skeleton"));
    return { pulse: pulse.animationName, spin: spin.animationName, sk: sk.animationName, tr: getComputedStyle(document.querySelector(".swn-btn")).transitionDuration };
  });
  m.pulse === "none" && m.spin === "none" && m.sk === "none" && parseFloat(m.tr) < 0.001 ? ok("reduced motion: pulse, spinner, skeleton and transitions are off") : fail(`reduced motion ${JSON.stringify(m)}`);
  await ctx.close();
}
{
  const { page, ctx } = await open("ink");
  const m = await page.evaluate(() => getComputedStyle(document.querySelector(".swn-live__dot"), "::after").animationName);
  m === "swn-pulse" ? ok("normal motion: the live pulse runs") : fail(`pulse animation ${m}`);
  await ctx.close();
}

await browser.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nall checks passed");
process.exit(failures ? 1 : 0);
