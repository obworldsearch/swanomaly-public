// Screenshots and checks of every desktop screen in Chromium, against the mock bridge: axe on each screen, horizontal overflow,
// a keyboard walk, and reduced motion. Run inside the dev image by apps/desktop/dev/run.sh. Screenshots go to .work/shots/desktop/<area>/
// (git-ignored): look at them, the figures in them are the mock bridge's demo numbers, not measurements.
import { mkdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..", "..");
const req = createRequire(join(ROOT, "tools", "acceptance", "package.json"));
const { chromium } = req("playwright-core");
const AXE = readFileSync(req.resolve("axe-core/axe.min.js"), "utf8");
const BASE = `http://127.0.0.1:${process.env.APP_PORT ?? 5173}`;
const MOCK = `http://127.0.0.1:${process.env.MOCK_PORT ?? 5174}/__mock/`;
const OUT_ROOT = process.env.SHOTS_DIR ?? join(ROOT, ".work", "shots", "desktop");
const AREAS = [[/^onb|^boot/, "onboarding"], [/^dash|^reduced|^keyboard/, "dashboard"], [/^ai/, "ai"], [/^devices|^engine/, "devices"], [/^block/, "celebration"], [/^wallet/, "wallet"]];
const outFor = (file) => { const base = file.replace(/^[0-9]+x[0-9]+-(ink|paper)-/, ""); const area = AREAS.find(([re]) => re.test(base))?.[1] ?? "screens"; const dir = join(OUT_ROOT, area); mkdirSync(dir, { recursive: true }); return join(dir, file); };
const only = process.argv.slice(2).filter((a) => !a.startsWith("--"));
// --tall shows a whole screen at once. The scenes are off unless --3d: without a graphics card the browser draws them on the processor, slowly.
const VIEWS = process.argv.includes("--tall") ? [[1200, 2300]] : process.argv.includes("--min") ? [[960, 640]] : process.argv.includes("--window") ? [[1200, 820]] : process.argv.includes("--small") ? [[1024, 720]] : [[1280, 800], [1024, 720]];
const THEMES = process.argv.includes("--ink") ? ["ink"] : ["ink", "paper"];

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH ?? "/usr/bin/chromium", args: ["--no-sandbox", ...(process.argv.includes("--3d") ? ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] : ["--disable-3d-apis"])] });
let failures = 0, shotsTaken = 0, axeRuns = 0;
const fail = (m) => { failures++; console.log(`FAIL  ${m}`); };
const ok = (m) => console.log(`ok    ${m}`);
const control = (what, body) => fetch(MOCK + what, { method: "POST", body: JSON.stringify(body ?? {}) }).then((r) => r.json());
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function openPage(ctx, scenario, theme, errors) {
  await control("scenario", { name: scenario, theme });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
  await page.goto(BASE);
  await page.waitForSelector("main#main, main", { timeout: 15000 });
  await page.evaluate(() => document.fonts.ready);
  return page;
}

async function check(page, label) {
  axeRuns++;
  await page.addScriptTag({ content: AXE }).catch(() => {});
  const res = await page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
    return r.violations.map((v) => `${v.id} (${v.impact}): ` + v.nodes.slice(0, 3).map((n) => n.target.join(" ") + " :: " + (n.any[0]?.message ?? n.failureSummary ?? "").slice(0, 140)).join(" | "));
  });
  if (res.length) for (const v of res) fail(`axe ${label}: ${v}`);
  const over = await page.evaluate(() => { const d = document.documentElement; const main = document.querySelector("main"); return { page: d.scrollWidth - d.clientWidth, main: main ? main.scrollWidth - main.clientWidth : 0 }; });
  if (over.page > 1 || over.main > 1) fail(`overflow ${label}: ${JSON.stringify(over)}`);
}

async function shot(page, label, name, { settle = 350, full = false } = {}) {
  await page.waitForTimeout(settle);
  await page.screenshot({ path: outFor(`${label}-${name}.png`), animations: "disabled", fullPage: full });
  shotsTaken++;
  await check(page, `${label} ${name}`);
}
const nav = (page, name) => page.locator('nav[aria-label="Main"]').getByRole("button", { name }).click();

async function run(name, fn) {
  if (only.length && !only.some((o) => name.startsWith(o))) return;
  for (const theme of THEMES) for (const [w, h] of VIEWS) {
    const errors = [];
    const ctx = await browser.newContext({ viewport: { width: w, height: h }, permissions: ["clipboard-read", "clipboard-write"] });
    const label = `${w}x${h}-${theme}`;
    try { await fn({ ctx, label, theme, errors, w, h }); } catch (e) { fail(`${name} ${label}: ${e.message.split("\n")[0]}`); }
    if (errors.length) fail(`${name} ${label}: console errors ${errors.slice(0, 3).join(" | ")}`);
    await ctx.close();
  }
  ok(`${name} done`);
}

// ---- Onboarding ----------------------------------------------------------------------------------------------------------------
await run("onboarding", async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, "first-run", theme, errors);
  await shot(page, label, "onb-1-welcome");
  await page.getByRole("button", { name: "Get started" }).click();
  await page.getByText("Sixty seconds of real attempts").waitFor();
  const text = await page.getByText("Sixty seconds of real attempts").innerText();
  if (!/\(8 cores\)/.test(text)) fail(`benchmark text lost the core count: ${text}`);
  await shot(page, label, "onb-2-benchmark");
  await page.getByRole("button", { name: "Run the benchmark" }).click();
  await page.waitForTimeout(1000);
  await shot(page, label, "onb-2b-benchmark-running");
  await page.getByTestId("benchmark").waitFor();
  await shot(page, label, "onb-2c-benchmark-done");
  await page.getByRole("button", { name: "Continue" }).click();
  await shot(page, label, "onb-3-wallet");
  await page.getByRole("button", { name: /Create a wallet/ }).click();
  await shot(page, label, "onb-3b-phrase");
  await page.getByLabel("I wrote the 24 words down").check();
  await page.getByRole("button", { name: "Continue" }).click();
  const labels = await page.getByLabel(/^Word \d+$/).evaluateAll((els) => els.map((e) => e.getAttribute("aria-label") ?? e.labels?.[0]?.textContent ?? ""));
  const inputs = page.getByLabel(/^Word \d+/);
  for (let i = 0; i < (await inputs.count()); i++) { const t = await inputs.nth(i).evaluate((e) => e.labels[0].textContent); await inputs.nth(i).fill(/Word 24/.test(t) ? "art" : "abandon"); }
  await shot(page, label, "onb-3c-check");
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByLabel("Password", { exact: true }).fill("test-password-123");
  await page.getByLabel("Password again").fill("test-password-123");
  await shot(page, label, "onb-3d-password");
  await page.getByRole("button", { name: "Save the wallet" }).click();
  await page.getByTestId("your-address").waitFor();
  await page.getByTestId("hybrid-sentence").waitFor();
  await shot(page, label, "onb-3e-address");
  await page.getByRole("button", { name: "Continue" }).click();
  await shot(page, label, "onb-4-mode-solo");
  await page.getByRole("radio", { name: /^Pool/ }).click();
  await page.getByLabel("Pool address").fill("swnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
  await page.getByLabel("Pool endpoint").fill("http://127.0.0.1:28556");
  await shot(page, label, "onb-4b-mode-pool");
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByLabel("I have read the notice").check();
  await shot(page, label, "onb-5-summary");
  await page.getByRole("button", { name: "Start using Swanomaly" }).click();
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  ok(`onboarding end to end ${label}`);
});

await run("onboarding-import", async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, "first-run", theme, errors);
  await page.getByRole("button", { name: "Get started" }).click();
  await page.getByRole("button", { name: "Skip" }).click();
  await page.getByRole("button", { name: /Import a recovery phrase/ }).click();
  await shot(page, label, "onb-3f-import");
  await page.goBack().catch(() => {});
});

await run("onboarding-payout", async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, "first-run", theme, errors);
  await page.getByRole("button", { name: "Get started" }).click();
  await page.getByRole("button", { name: "Skip" }).click();
  await page.getByRole("button", { name: /Payout address only/ }).click();
  await page.getByLabel(/address$/).fill("hello");
  await shot(page, label, "onb-3g-payout-error");
});

await run("boot", async ({ ctx, label, theme, errors }) => {
  await control("scenario", { name: "running", theme });
  const page = await ctx.newPage();
  await page.route("**/invoke/state", (r) => r.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "the core did not start" }) }));
  await page.goto(BASE);
  await page.getByText("The miner could not start its core").waitFor();
  await shot(page, label, "boot-error");
  errors.length = 0;
});

// ---- Dashboard in every state --------------------------------------------------------------------------------------------------
const dash = (scenario, name, extra) => run(`dashboard-${name}`, async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, scenario, theme, errors);
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  if (extra) await extra(page);
  const scrollShot = async () => { await page.evaluate(() => { const m = document.querySelector("main#main"); m.scrollTo({ top: m.clientHeight * 0.9 }); }); await shot(page, label, `dash-${name}-p2`, { settle: 600 }); };
  await shot(page, label, `dash-${name}`, { settle: ["running", "pool", "no-gpu-engine", "gpu-engine", "card-only"].includes(scenario) ? 7000 : 2500 });
  await scrollShot();
});
await dash("running", "running");
await dash("stopped", "stopped");
await dash("paused", "paused-heat");
await dash("error", "error");
await dash("node-down", "node-unreachable");
await dash("no-gpu", "no-gpu");
await dash("no-payout", "no-payout");
await dash("empty", "empty");
await dash("pool", "pool");
await dash("no-gpu-engine", "no-gpu-engine");
await dash("gpu-engine", "gpu-engine");
await dash("card-only", "card-only");
await dash("ai-waiting", "ai-waiting");
await dash("ai-down", "ai-down");
await dash("testnet", "testnet");
await run("dashboard-offline", async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, "running", theme, errors);
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  await ctx.setOffline(true);
  await page.evaluate(() => window.dispatchEvent(new Event("offline")));
  await page.waitForTimeout(1500);
  await shot(page, label, "dash-no-network");
  errors.length = 0;
});

await run("heartbeat-long", async ({ ctx, label, theme, errors, w }) => {
  if (w !== 1280) return;
  const page = await openPage(ctx, "running", theme, errors);
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  await shot(page, label, "dash-running-after-50s", { settle: 50000 });
});

await run("block-found", async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, "running", theme, errors);
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  await page.waitForTimeout(2500);
  await control("block");
  const dialog = page.getByRole("dialog");
  await dialog.waitFor();
  await page.waitForTimeout(1100);
  const fx = await page.evaluate(() => { const sw = document.querySelector(".dk-celebrate__sweep"); const cs = getComputedStyle(sw); const r = sw.getBoundingClientRect(); return { display: cs.display, anim: cs.animationName, left: Math.round(r.left), width: Math.round(r.width) }; });
  if (fx.display !== "block" || fx.anim !== "dk-sweep") fail(`block found: the light sweep is not running: ${JSON.stringify(fx)}`); else ok(`block found: light sweep running ${JSON.stringify(fx)}`);
  await page.screenshot({ path: outFor(`${label}-block-found-sweep.png`) });
  shotsTaken++;
  await shot(page, label, "block-found", { settle: 2200 });
  const focused = await page.evaluate(() => document.activeElement?.textContent);
  if (focused !== "Close") fail(`block found: focus is on "${focused}", not on Close`);
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
});

// ---- Other screens ----------------------------------------------------------------------------------------------------------------------
const screen = (name, label2, scenario = "running", extra, settle = 1500, heading = label2.split(" ")[0], pages = 1) => run(`screen-${name}`, async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, scenario, theme, errors);
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  await nav(page, label2);
  await page.getByRole("heading", { level: 1, name: new RegExp(heading) }).waitFor();
  if (extra) await extra(page);
  await shot(page, label, name, { settle, full: false });
  for (let i = 1; i < pages; i++) {
    await page.evaluate((k) => { const m = document.querySelector("main#main"); m.scrollTo({ top: k * m.clientHeight * 0.88 }); }, i);
    await shot(page, label, `${name}-p${i + 1}`, { settle: 600 });
  }
});
await screen("ai", "AI models", "running", undefined, 2500, "AI models", 3);
await screen("ai-fin-negative", "AI models", "running", async (page) => { await page.getByRole("button", { name: /FIN-01/ }).click(); }, 2000, "AI models", 1);
await screen("ai-sw4-reserve", "AI models", "running", async (page) => { await page.getByRole("button", { name: /SWX-04/ }).click(); await page.getByTestId("ai-model").scrollIntoViewIfNeeded(); }, 2000, "AI models", 2);
await screen("ai-waiting", "AI models", "ai-waiting", undefined, 2000, "AI models", 2);
await screen("ai-before", "AI models", "ai-before", undefined, 2000, "AI models");
await screen("ai-eighth", "AI models", "eighth-task", async (page) => { await page.getByText("training only, never mined").first().scrollIntoViewIfNeeded(); }, 2000, "AI models");
await screen("test-build-network", "Network and pool", "test-build", undefined, 2000, "Network and pool");
await screen("ai-one-window", "AI models", "ai-one-window", undefined, 2000, "AI models");
await screen("ai-down", "AI models", "ai-down", undefined, 2000, "AI models");
await screen("ai-testnet", "AI models", "testnet", undefined, 2000, "AI models", 2);
await screen("devices", "Devices");
await screen("devices-cpu-gpu", "Devices", "cpu-gpu", undefined, 6000, "Devices", 3);
await screen("devices-two-cards", "Devices", "two-cards", undefined, 6000, "Devices", 3);
await screen("devices-no-gpu-engine", "Devices", "no-gpu-engine", undefined, 6000);
await screen("devices-card-only", "Devices", "card-only", undefined, 6000);
await screen("devices-no-gpu", "Devices", "no-gpu");
await screen("earnings", "Earnings");
await screen("earnings-empty", "Earnings", "empty");
await screen("seals", "Seals", "running", undefined, 1500, "Seal");
await screen("seals-empty", "Seals", "empty", undefined, 1500, "Seal");
await screen("network", "Network and pool");
await screen("network-pool", "Network and pool", "pool");
await screen("network-down", "Network and pool", "node-down");
await screen("settings", "Settings");
await screen("diagnostics", "Diagnostics");
await screen("diagnostics-empty", "Diagnostics", "empty");
await screen("updates", "Updates", "running", undefined, 1500, "Version");
await screen("wallet-locked", "Wallet");
await screen("wallet-none", "Wallet", "no-payout");
await screen("settings-recovery", "Settings", "running", async (page) => {
  await page.getByLabel("Password").fill("test-password-123");
  await page.getByRole("button", { name: "Show the recovery phrase" }).click();
  await page.getByRole("list", { name: "Recovery phrase" }).waitFor();
});

await run("wallet-send", async ({ ctx, label, theme, errors }) => {
  const page = await openPage(ctx, "running", theme, errors);
  await nav(page, "Wallet");
  await page.getByTestId("balance").waitFor();
  await page.getByLabel("Password").fill("test-password-123");
  await page.getByRole("button", { name: "Unlock" }).click();
  await page.getByLabel("Recipient address").waitFor();
  await shot(page, label, "wallet-send-1-details");
  await page.getByLabel("Recipient address").fill("swnm1qrtxmdy6kquvpzhssh0alzatcq4yynvweyeqldjn");
  await page.getByLabel(/Amount/).fill("1.5");
  await page.getByLabel(/Memo/).fill("thanks");
  await page.getByRole("button", { name: "Review payment" }).click();
  await page.getByTestId("review").waitFor();
  await shot(page, label, "wallet-send-2-review");
  const press = page.getByRole("button", { name: /Seal and send/ });
  const box = await press.boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(500);
  await page.screenshot({ path: outFor(`${label}-wallet-send-2b-holding.png`) }); shotsTaken++;
  await page.waitForTimeout(1000);
  await page.mouse.up();
  await page.getByText("Sealed and sent").waitFor();
  await shot(page, label, "wallet-send-3-sent");
  await page.getByText("Advanced: classical address").click();
  await shot(page, label, "wallet-advanced", { full: true });
});

// ---- Keyboard walk and reduced motion -------------------------------------------------------------------------------------------------------
if (!only.length || only.includes("keyboard")) {
  const errors = [];
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await openPage(ctx, "running", "ink", errors);
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  const seen = [];
  for (let i = 0; i < 34; i++) {
    await page.keyboard.press("Tab");
    const info = await page.evaluate(() => {
      const e = document.activeElement; if (!e || e === document.body) return null;
      const r = e.getBoundingClientRect(); const cs = getComputedStyle(e);
      return { name: (e.getAttribute("aria-label") || e.textContent || e.tagName).trim().slice(0, 40), w: Math.round(r.width), h: Math.round(r.height), outline: cs.outlineStyle !== "none" && parseFloat(cs.outlineWidth) >= 2, shadow: cs.boxShadow !== "none", tag: e.tagName };
    });
    if (!info) continue;
    seen.push(info);
  }
  const small = seen.filter((s) => (s.w < 24 || s.h < 24) && !/skip/i.test(s.name)); const noFocus = seen.filter((s) => !s.outline && !s.shadow);
  if (small.length) fail(`keyboard: targets under 24 px: ${JSON.stringify(small)}`); else ok(`keyboard: ${seen.length} stops, all targets >= 24 px`);
  if (noFocus.length) fail(`keyboard: no visible focus on ${JSON.stringify(noFocus.map((s) => s.name))}`); else ok("keyboard: visible focus indicator on every stop");
  await page.screenshot({ path: outFor("keyboard-focus.png") }); shotsTaken++;
  // Navigation by keyboard: focus lands on the page title.
  await page.locator('nav[aria-label="Main"]').getByRole("button", { name: "Devices" }).focus();
  await page.keyboard.press("Enter");
  await page.waitForTimeout(300);
  const f = await page.evaluate(() => document.activeElement?.textContent);
  if (f !== "Devices") fail(`keyboard: focus after navigation is "${f}", not the page title`); else ok("keyboard: focus moves to the page title after navigation");
  await ctx.close();
}
if (!only.length || only.includes("reduced")) {
  const errors = [];
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, reducedMotion: "reduce" });
  const page = await openPage(ctx, "running", "ink", errors);
  await page.getByRole("heading", { name: "Dashboard" }).waitFor();
  await page.waitForTimeout(4000);
  await page.screenshot({ path: outFor("reduced-motion-dashboard.png") }); shotsTaken++;
  await control("block");
  await page.getByRole("dialog").waitFor();
  const st = await page.evaluate(() => { const sw = document.querySelector(".dk-celebrate__sweep"); const card = document.querySelector(".dk-celebrate__card"); return { sweep: sw ? getComputedStyle(sw).display : "absent", dataSweep: document.querySelector(".dk-celebrate")?.hasAttribute("data-sweep"), cardAnim: getComputedStyle(card).animationName }; });
  if (st.sweep !== "none" && st.sweep !== "absent") fail(`reduced motion: sweep is ${st.sweep}`); else ok("reduced motion: no light sweep, no rise animation on the celebration");
  if (st.cardAnim !== "none") fail(`reduced motion: card animation ${st.cardAnim}`);
  await page.screenshot({ path: outFor("reduced-motion-block-found.png") }); shotsTaken++;
  await check(page, "reduced-motion block found");
  await ctx.close();
}

await browser.close();
console.log(`\n${shotsTaken} screenshots, ${axeRuns} axe runs, ${failures} failures`);
process.exit(failures ? 1 : 0);
