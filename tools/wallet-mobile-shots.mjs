// Screenshots, axe and overflow checks of the mobile wallet through its web export (premium redesign, phase 4b), 390 px wide,
// ink and paper, against the mock of the public API (tools/wallet-mock-api.mjs). Run inside the dev image after
// `cd apps/mobile && EXPO_NO_TELEMETRY=1 CI=1 node node_modules/expo/bin/cli export --platform web --output-dir dist && node scripts/copy-fonts.mjs`:
//
//   node tools/wallet-mobile-shots.mjs <out dir> [--only <screen prefix>] [--themes ink,paper] [--widths 375,1280] [--scenarios onboarding,main,send,states,animation,pulse] [--overflow]
//
// The mock of the public API has no network documents: tools/wallet-mobile-routes.mjs gives the page under test the network
// documents and launch-table blocks, so the pulse card is checked in every state it can be in (full, first scan unfinished, no
// history, nothing).
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { OTHER, OTHER_CLASSICAL, PASSWORD, PHRASE, accounts, api, mock, reset } from "./wallet-mock-api.mjs";
import { installRoutes, pulse } from "./wallet-mobile-routes.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const req = createRequire(join(HERE, "acceptance", "package.json"));
const { chromium } = req("playwright-core");
const AXE = readFileSync(req.resolve("axe-core/axe.min.js"), "utf8");
const argv = process.argv.slice(2);
const OUT = argv[0] && !argv[0].startsWith("--") ? argv[0] : "/tmp/wallet-mobile-shots";
const flag = (n) => argv.includes(`--${n}`);
const opt = (n, d) => (argv.includes(`--${n}`) ? argv[argv.indexOf(`--${n}`) + 1] : d);
const ONLY = opt("only", "");
const SCEN = opt("scenarios", "onboarding,main,send,states,animation,pulse").split(",");
const THEMES = opt("themes", "ink,paper").split(",");
const WIDTHS = opt("widths", "375").split(",").map(Number);
const BASE = "http://127.0.0.1:3400/";
mkdirSync(OUT, { recursive: true });

const server = spawn("node", [join(HERE, "mobile-web-serve.mjs"), join(HERE, "..", "apps", "mobile", "dist"), "3400", "http://127.0.0.1:38550"], { stdio: "ignore" });
await new Promise((r) => setTimeout(r, 1_500));
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH ?? "/usr/bin/chromium", args: ["--no-sandbox"] });
let failures = 0;
const log = (s) => console.log(s);
const fail = (s) => {
  failures++;
  log(`FAIL  ${s}`);
};
const slug = (s) => s.replace(/[^a-z0-9]+/gi, "-").toLowerCase();
let tag = "";

async function context(theme, width, reduced = true) {
  const ctx = await browser.newContext({ viewport: { width, height: 844 }, colorScheme: theme === "ink" ? "dark" : "light", reducedMotion: reduced ? "reduce" : "no-preference", permissions: ["clipboard-read", "clipboard-write"] });
  await ctx.addInitScript((t) => localStorage.setItem("swanomaly.theme", t), theme);
  await ctx.route("**/__axe.js", (r) => r.fulfill({ contentType: "text/javascript", body: AXE }));
  await installRoutes(ctx, mock);
  const page = await ctx.newPage();
  page.errors = [];
  page.on("pageerror", (e) => page.errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && page.errors.push(m.text()));
  return { ctx, page };
}

async function shoot(page, name, { axe = true } = {}) {
  if (ONLY && !name.startsWith(ONLY)) return;
  await page.waitForTimeout(450);
  // The scroll area holds the page: grow the window to its content for a full-length picture, then put it back.
  await page.evaluate(() => document.querySelectorAll("*").forEach((d) => d.scrollTop > 0 && (d.scrollTop = 0)));
  const h = await page.evaluate(() => Math.max(844, ...[...document.querySelectorAll("*")].filter((d) => d.scrollHeight > d.clientHeight + 2 && getComputedStyle(d).overflowY !== "visible" && getComputedStyle(d).overflowY !== "hidden").map((d) => d.scrollHeight + 140)));
  await page.setViewportSize({ width: page.viewportSize().width, height: Math.min(h, 4000) });
  await page.waitForTimeout(250);
  await page.screenshot({ path: join(OUT, `${slug(name)}-${tag}.png`), animations: "disabled" });
  if (axe) {
    await page.addScriptTag({ url: `${BASE}__axe.js` });
    const res = await page.evaluate(async () => {
      const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
      return r.violations.map((v) => `${v.id} (${v.impact}): ${v.nodes.slice(0, 3).map((n) => n.target.join(" ")).join(" | ")}`);
    });
    if (res.length === 0) log(`ok    ${name} ${tag}: axe 0`);
    else for (const v of res) fail(`${name} ${tag}: ${v}`);
  }
  await page.setViewportSize({ width: page.viewportSize().width, height: 844 });
}

const tab = (page, label) => page.getByRole("tab", { name: label, exact: true }).click();
const btn = (page, label) => page.getByRole("button", { name: label, exact: true });

async function importWallet(page) {
  await page.goto(BASE);
  await btn(page, "Import a recovery phrase").click();
  await page.getByLabel("24 words", { exact: true }).fill(PHRASE);
  await btn(page, "Continue").click();
  await btn(page, "This is my wallet").click();
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await btn(page, "Save the wallet").click();
  await page.getByRole("tab", { name: "Home", exact: true }).waitFor({ timeout: 40_000 });
}
const settled = async (page) => {
  await page.locator('[data-testid="balance"]').waitFor();
  await page.waitForTimeout(600);
};

async function onboarding(page) {
  reset();
  await page.goto(BASE);
  await btn(page, "Create a new wallet").waitFor();
  await shoot(page, "onb-1-welcome");
  await btn(page, "Create a new wallet").click();
  await shoot(page, "onb-2-write-hidden");
  await btn(page, "Show the 24 words").click();
  await shoot(page, "onb-3-write");
  const phrase = await page.evaluate(() => [...document.querySelectorAll('[aria-label="Recovery phrase"] > div')].flatMap((row) => [...row.children].map((c) => c.lastElementChild.textContent.trim())));
  if (phrase.length !== 24) throw new Error(`read ${phrase.length} words`);
  await page.getByRole("checkbox", { name: "I wrote down all 24 words, in order." }).click();
  await btn(page, "Continue").click();
  await shoot(page, "onb-4-check");
  const asked = await page.evaluate(() => [...document.querySelectorAll('input[aria-label^="Word "]')].map((i) => i.getAttribute("aria-label")));
  for (const l of asked) await page.getByLabel(l, { exact: true }).fill(phrase[Number(l.slice(5)) - 1]);
  await btn(page, "Continue").click();
  await shoot(page, "onb-5-lock");
  await page.getByLabel("Password", { exact: true }).fill("short");
  await btn(page, "Save the wallet").click();
  await shoot(page, "onb-5-lock-error");
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await btn(page, "Save the wallet").click();
  await page.getByRole("tab", { name: "Home", exact: true }).waitFor({ timeout: 40_000 });
  await settled(page);
  await shoot(page, "onb-6-first-home");
  await page.evaluate(() => localStorage.clear());
  await page.goto(BASE);
  await btn(page, "Import a recovery phrase").click();
  await shoot(page, "onb-7-import");
  await page.getByLabel("24 words", { exact: true }).fill("abandon abandon abandon");
  await btn(page, "Continue").click();
  await shoot(page, "onb-7-import-error");
  await page.getByLabel("24 words", { exact: true }).fill(PHRASE);
  await btn(page, "Continue").click();
  await page.locator('[data-testid="restore-hybrid"]').waitFor();
  const shownRestore = await page.locator('[data-testid="restore-hybrid"]').getAttribute("aria-label");
  if (shownRestore !== `Address ${accounts.hybrid.address}`) fail(`restore check shows ${shownRestore}`);
  await shoot(page, "onb-8-restore-check");
}

async function main(page) {
  reset({ delay: 1_200 });
  await importWallet(page);
  await shoot(page, "home-loading", { axe: false });
  reset();
  await settled(page);
  await page.waitForTimeout(2_000);
  await shoot(page, "home");
  await btn(page, "Receive").first().click();
  await page.locator('[data-testid="address"]').waitFor();
  const shown = await page.locator('[data-testid="address"]').getAttribute("aria-label");
  if (shown !== `Address ${accounts.hybrid.address}`) fail(`receive shows ${shown}`);
  await shoot(page, "receive");
  await btn(page, "Copy address").click();
  await shoot(page, "receive-copied", { axe: false });
  await page.getByRole("radio", { name: /^Classical account/ }).click();
  await page.locator('[data-testid="classical-address"]').waitFor();
  await shoot(page, "receive-classical");
  await page.getByRole("radio", { name: /^Hybrid account/ }).click();
  await btn(page, "Home").click();
  await page.locator('[data-testid="account-classical"]').click();
  await page.waitForTimeout(900);
  await shoot(page, "home-classical");
  await page.locator('[data-testid="account-hybrid"]').click();
  await tab(page, "Activity");
  await page.locator('[data-testid="activity-row"]').first().waitFor();
  await shoot(page, "activity");
  await page.locator('[data-testid="activity-row"]').first().click();
  await page.locator('[data-testid="tx-id"]').waitFor();
  await shoot(page, "activity-detail");
  await tab(page, "Rigs");
  await shoot(page, "rigs");
  await tab(page, "Explore");
  await page.waitForTimeout(800);
  await shoot(page, "explore-chain");
  await btn(page, "Seals").click().catch(() => page.getByRole("radio", { name: "Seals" }).click());
  await page.waitForTimeout(800);
  await shoot(page, "explore-seals");
  await tab(page, "Settings");
  await page.locator('[data-testid="classical-address-settings"]').waitFor();
  await shoot(page, "settings");
  await page.getByLabel("Password", { exact: true }).first().fill(PASSWORD);
  await btn(page, "Show the recovery phrase").click();
  await page.locator('[aria-label="Recovery phrase"]').waitFor();
  await shoot(page, "settings-phrase");
  await btn(page, "Hide the phrase").click();
  await btn(page, "Move the funds to my hybrid address").click();
  await shoot(page, "settings-sweep");
  await btn(page, "Cancel").click();
  await btn(page, "Convert the classical address in place").click();
  await shoot(page, "settings-convert");
}

async function send(page) {
  reset();
  await importWallet(page);
  await settled(page);
  await page.locator('[data-testid="home-send"]').click();
  await page.getByLabel("Recipient address").waitFor();
  await shoot(page, "send-1-recipient");
  await page.getByLabel("Recipient address").fill(OTHER.slice(0, 30));
  await page.getByLabel("Recipient address").blur();
  await shoot(page, "send-1-invalid");
  await page.getByLabel("Recipient address").fill(OTHER);
  await page.locator('[data-testid="recipient-kind"]').waitFor();
  await shoot(page, "send-1-ok");
  await btn(page, "Continue").click();
  await page.getByLabel("Amount", { exact: true }).waitFor();
  await shoot(page, "send-2-amount");
  await page.getByLabel("Amount", { exact: true }).fill("99");
  await shoot(page, "send-2-toomuch", { axe: false });
  await page.getByLabel("Amount", { exact: true }).fill("1.5");
  await page.locator('[data-testid="send-fee"]').waitFor();
  await shoot(page, "send-2-fee");
  await btn(page, "Review").click();
  await page.locator('[data-testid="confirm-send"]').waitFor();
  await shoot(page, "send-3-review");
  mock.confirmDelay = 7_000;
  await page.locator('[data-testid="confirm-send"]').click();
  await page.getByText("Payment sent to the network").waitFor({ timeout: 15_000 });
  await shoot(page, "send-4-pending");
  await page.getByText("Payment confirmed").waitFor({ timeout: 30_000 });
  await shoot(page, "send-4-confirmed");
  await btn(page, "View in activity").click();
  await page.locator('[data-testid="tx-id"]').waitFor();
  await shoot(page, "activity-detail-after-send");
  await btn(page, "Activity").click();
  await page.locator('[data-testid="activity-row"]').first().waitFor();
  await shoot(page, "activity-after-send");
  await tab(page, "Home");
  await page.locator('[data-testid="home-send"]').click();
  await page.getByLabel("Recipient address").fill(OTHER_CLASSICAL);
  await btn(page, "Continue").click();
  await page.getByLabel("Amount", { exact: true }).fill("0.25");
  await btn(page, "Review").click();
  mock.fail = true;
  await page.locator('[data-testid="confirm-send"]').click();
  await page.getByText("Payment not sent").waitFor();
  await shoot(page, "send-4-failed");
  mock.fail = false;
  await btn(page, "Edit payment").click();
  await page.getByText("Advanced: send from the classical address").click();
  await page.getByRole("radio", { name: /^Classical/ }).click();
  await shoot(page, "send-2-classical");
}

async function states(page) {
  reset({ empty: true });
  await importWallet(page);
  await settled(page);
  await page.waitForTimeout(1_500);
  await shoot(page, "home-empty");
  await tab(page, "Activity");
  await page.waitForTimeout(600);
  await shoot(page, "activity-empty");
  reset();
  await tab(page, "Home");
  await settled(page);
  await page.waitForTimeout(5_000);
  mock.down = true;
  await page.waitForTimeout(5_500);
  await shoot(page, "home-offline");
  await page.locator('[data-testid="home-send"]').click();
  await page.getByLabel("Recipient address").fill(OTHER);
  await btn(page, "Continue").click();
  await page.getByLabel("Amount", { exact: true }).fill("1");
  await shoot(page, "send-2-offline", { axe: false });
  // Unknown balance: offline from the first read.
  await page.goto(BASE);
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await btn(page, "Unlock").click();
  await page.getByLabel("Balance unknown").waitFor({ timeout: 40_000 });
  await shoot(page, "home-unknown");
  await tab(page, "Activity");
  await page.waitForTimeout(600);
  await shoot(page, "activity-error");
  mock.down = false;
  await tab(page, "Settings");
  await btn(page, "Lock now").click();
  await btn(page, "Unlock").waitFor();
  await shoot(page, "unlock");
  await page.getByLabel("Password", { exact: true }).fill("wrong password");
  await btn(page, "Unlock").click();
  await page.getByText("That password did not open the wallet").waitFor({ timeout: 40_000 });
  await shoot(page, "unlock-error");
}

async function animation(page) {
  reset({ confirmDelay: 2_500 });
  await importWallet(page);
  await settled(page);
  await page.locator('[data-testid="home-send"]').click();
  await page.getByLabel("Recipient address").fill(OTHER);
  await btn(page, "Continue").click();
  await page.getByLabel("Amount", { exact: true }).fill("0.5");
  await btn(page, "Review").click();
  await page.locator('[data-testid="confirm-send"]').click();
  await page.getByText("Payment confirmed").waitFor({ timeout: 30_000 });
  for (const ms of [150, 450, 1_100]) {
    await page.waitForTimeout(ms === 150 ? 150 : ms === 450 ? 300 : 650);
    await page.screenshot({ path: join(OUT, `anim-confirm-${ms}-${tag}.png`), animations: "allow", clip: { x: 0, y: 150, width: Math.min(WIDTHS[0], 720), height: 360 } });
  }
}

async function pulseStates(page) {
  for (const mode of ["full", "partial", "network-only", "none"]) {
    pulse.mode = mode;
    reset();
    if (mode === "full") await importWallet(page);
    else {
      await page.goto(BASE);
      await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
      await btn(page, "Unlock").click();
      await page.getByRole("tab", { name: "Home", exact: true }).waitFor({ timeout: 40_000 });
    }
    await settled(page);
    await page.locator('[data-testid="pulse-height"]').waitFor();
    await page.waitForTimeout(1_800);
    const text = await page.locator('[data-testid="pulse-addresses"]').textContent();
    const expected = { full: "418", partial: "131", "network-only": "418", none: "Not read" }[mode];
    if (text !== expected) fail(`pulse ${mode}: addresses show "${text}", expected "${expected}"`);
    await shoot(page, `pulse-${mode}`);
  }
  pulse.mode = "full";
}

async function run(name, fn) {
  if (!SCEN.includes(name)) return;
  for (const width of WIDTHS) for (const theme of THEMES) {
    tag = `${theme}-${width}`;
    const { ctx, page } = await context(theme, width, name !== "animation");
    try {
      await fn(page);
      if (page.errors.length) fail(`${name} ${tag}: page errors: ${[...new Set(page.errors)].join(" | ").slice(0, 400)}`);
    } catch (e) {
      fail(`${name} ${tag}: ${String(e).split("\n")[0]}`);
      await page.screenshot({ path: join(OUT, `error-${name}-${tag}.png`) }).catch(() => {});
    }
    await ctx.close();
  }
}

async function overflow() {
  for (const theme of THEMES) {
    tag = `${theme}-320`;
    const { ctx, page } = await context(theme, 320);
    reset();
    await page.goto(BASE);
    const check = async (name) => {
      await page.waitForTimeout(500);
      const r = await page.evaluate(() => {
        const vw = document.documentElement.clientWidth;
        const wide = [...document.querySelectorAll("body *")].filter((e) => {
          const b = e.getBoundingClientRect();
          return b.width > 0 && (b.right > vw + 1 || b.left < -1);
        });
        return { sw: document.documentElement.scrollWidth, vw, wide: wide.slice(0, 3).map((e) => `${e.tagName}:${(e.textContent ?? "").slice(0, 30)}`) };
      });
      if (r.sw > r.vw || r.wide.length) fail(`overflow ${name} ${tag}: scrollWidth ${r.sw} > ${r.vw} ${r.wide.join(", ")}`);
      else log(`ok    overflow ${name} ${tag}`);
    };
    await btn(page, "Create a new wallet").waitFor();
    await check("welcome");
    await btn(page, "Create a new wallet").click();
    await btn(page, "Show the 24 words").click();
    await check("write");
    await importWallet(page);
    await settled(page);
    await check("home");
    for (const n of ["Activity", "Rigs", "Explore", "Settings"]) {
      await tab(page, n);
      await check(n.toLowerCase());
    }
    await tab(page, "Activity");
    await page.locator('[data-testid="activity-row"]').first().click();
    await check("activity-detail");
    await tab(page, "Home");
    await page.locator('[data-testid="home-receive"]').click();
    await check("receive");
    await btn(page, "Home").click();
    await page.locator('[data-testid="home-send"]').click();
    await page.getByLabel("Recipient address").fill(OTHER);
    await check("send-1");
    await btn(page, "Continue").click();
    await page.getByLabel("Amount", { exact: true }).fill("1.5");
    await check("send-2");
    await btn(page, "Review").click();
    await check("send-3");
    await ctx.close();
  }
}

try {
  if (flag("overflow")) await overflow();
  else {
    await run("onboarding", onboarding);
    await run("main", main);
    await run("send", send);
    await run("states", states);
    await run("animation", animation);
    await run("pulse", pulseStates);
  }
} finally {
  await browser.close();
  api.close();
  server.kill();
}
log(failures === 0 ? "ALL OK" : `${failures} failure(s)`);
process.exit(failures === 0 ? 0 : 1);
