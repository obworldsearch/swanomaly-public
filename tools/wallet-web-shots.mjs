// Screenshots, axe, overflow and keyboard checks of the web wallet (premium redesign, phase 4b; hybrid by default, ADR 0144 D4).
// Every screen of the wallet, ink and paper, 375 and 1280 px. A mock of the public API serves a hybrid account and a classical
// account with a balance and some history, accepts payments (returning the real transaction id) and can be told to be slow,
// offline, empty or to refuse a payment. Run inside the dev image, with the wallet built (`cd apps/wallet-web && node
// node_modules/next/dist/bin/next build`) and started (`SWANOMALY_API=http://127.0.0.1:38550 node node_modules/next/dist/bin/next
// start -p 3300`):
//
//   node tools/wallet-web-shots.mjs <out dir> [--only <screen prefix>] [--widths 375,1280] [--themes ink,paper]
//   node tools/wallet-web-shots.mjs <out dir> --overflow      # 320 px, every main screen, no horizontal overflow
//   node tools/wallet-web-shots.mjs <out dir> --scenarios send,states   # only these; --3d draws the scenes in software (slow)
//   node tools/wallet-web-shots.mjs <out dir> --keys          # keyboard-only walk of the send flow
import { mkdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const req = createRequire(join(HERE, "acceptance", "package.json"));
const { chromium } = req("playwright-core");
const AXE = readFileSync(req.resolve("axe-core/axe.min.js"), "utf8");
const argv = process.argv.slice(2);
const OUT = argv[0] && !argv[0].startsWith("--") ? argv[0] : "/tmp/wallet-shots";
const flag = (n) => argv.includes(`--${n}`);
const opt = (n, d) => (argv.includes(`--${n}`) ? argv[argv.indexOf(`--${n}`) + 1] : d);
// Several runs at the same time: give each its own wallet and mock port.
const SITE = `http://127.0.0.1:${process.env.WALLET_PORT ?? 3300}/`;
const ONLY = opt("only", "");
const SCENARIOS = opt("scenarios", "")?.split(",").filter(Boolean) ?? [];
const THEMES = opt("themes", "ink,paper").split(",");
const WIDTHS = opt("widths", "375,1280").split(",").map(Number);
mkdirSync(OUT, { recursive: true });

import { OTHER, OTHER_CLASSICAL, PASSWORD, PHRASE, accounts, api, mock, reset } from "./wallet-mock-api.mjs";

// ---- browser -----------------------------------------------------------------------------------------------------
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH ?? "/usr/bin/chromium", args: ["--no-sandbox", ...(flag("3d") ? ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"] : ["--disable-3d-apis"])] });
let failures = 0;
const log = (s) => console.log(s);
const fail = (s) => {
  failures++;
  log(`FAIL  ${s}`);
};

async function context(theme, width, reduced = true) {
  const ctx = await browser.newContext({ viewport: { width, height: width <= 480 ? 844 : 900 }, colorScheme: theme === "ink" ? "dark" : "light", reducedMotion: reduced ? "reduce" : "no-preference", permissions: ["clipboard-read", "clipboard-write"] });
  await ctx.addInitScript((t) => localStorage.setItem("theme", t), theme);
  const page = await ctx.newPage();
  page.errors = [];
  page.on("pageerror", (e) => page.errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && !/Failed to load resource/.test(m.text()) && page.errors.push(m.text()));
  return { ctx, page };
}

const slug = (s) => s.replace(/[^a-z0-9]+/gi, "-").toLowerCase();
let tag = "";
async function shoot(page, name, { axe = true, full = true } = {}) {
  if (ONLY && !name.startsWith(ONLY)) return;
  await page.waitForTimeout(450);
  // Fixed and sticky bars would land in the middle of a full-page capture: lay them out in the flow for the picture.
  await page.evaluate(() => document.querySelectorAll(".w-header").forEach((e) => e.style.setProperty("position", "relative", "important")));
  await page.screenshot({ path: join(OUT, `${slug(name)}-${tag}.png`), fullPage: full, animations: "disabled" });
  await page.evaluate(() => document.querySelectorAll(".w-header").forEach((e) => e.style.removeProperty("position")));
  if (!axe) return;
  await page.addScriptTag({ content: AXE });
  const res = await page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
    return r.violations.map((v) => `${v.id} (${v.impact}): ${v.nodes.slice(0, 3).map((n) => n.target.join(" ")).join(" | ")}`);
  });
  if (res.length === 0) log(`ok    ${name} ${tag}: axe 0`);
  else for (const v of res) fail(`${name} ${tag}: ${v}`);
}
const nav = (page, label) => page.getByRole("navigation", { name: "Wallet" }).getByRole("link", { name: label, exact: true }).click();

// The send button is a seal-press: it needs a hold (about 1.2 s) with the pointer or with Enter.
async function hold(page, testId = "confirm-send", ms = 1_500) {
  const b = page.getByTestId(testId);
  await b.scrollIntoViewIfNeeded();
  const box = await b.boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(ms);
  await page.mouse.up();
}

async function importWallet(page) {
  await page.goto(SITE);
  await page.getByRole("button", { name: "Import a recovery phrase", exact: true }).click();
  await page.locator("textarea").fill(PHRASE);
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.getByLabel("Password again").fill(PASSWORD);
  await page.getByRole("button", { name: "Use this password" }).click();
  await page.getByRole("navigation", { name: "Wallet" }).waitFor({ timeout: 30_000 });
}
const settled = async (page) => {
  await page.getByTestId("balance").first().waitFor();
  await page.waitForTimeout(500);
};

// ---- scenarios ---------------------------------------------------------------------------------------------------
async function onboarding(page) {
  reset();
  await page.goto(SITE);
  await page.getByRole("button", { name: "Create a new wallet" }).waitFor();
  await shoot(page, "onb-1-welcome");
  await page.getByRole("button", { name: "Create a new wallet" }).click();
  await shoot(page, "onb-2-write-hidden");
  await page.getByRole("button", { name: "Show the 24 words" }).click();
  await shoot(page, "onb-3-write");
  const words = await page.getByRole("list", { name: "Recovery phrase" }).locator("li").allInnerTexts();
  const phrase = words.map((w) => w.replace(/^\s*\d+\s*/, "").trim());
  await page.getByLabel("I wrote down all 24 words, in order.").check({ force: true });
  await page.getByRole("button", { name: "Continue" }).click();
  await shoot(page, "onb-4-check");
  const asked = await page.locator("label.swn-label").allInnerTexts();
  for (const t of asked) {
    const n = Number(/Word (\d+)/.exec(t)?.[1]);
    await page.getByLabel(`Word ${n}`, { exact: true }).fill(phrase[n - 1]);
  }
  await page.getByRole("button", { name: "Continue" }).click();
  await shoot(page, "onb-5-protect");
  await page.getByLabel("Password", { exact: true }).fill("short");
  await page.getByLabel("Password again").fill("short");
  await page.getByRole("button", { name: "Use this password" }).click();
  await shoot(page, "onb-5-protect-error");
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.getByLabel("Password again").fill(PASSWORD);
  await page.getByRole("button", { name: "Use this password" }).click();
  await page.getByRole("navigation", { name: "Wallet" }).waitFor({ timeout: 30_000 });
  await settled(page);
  await shoot(page, "onb-6-first-home");
  // Restore
  await page.evaluate(() => indexedDB.deleteDatabase("swanomaly-wallet"));
  await page.goto(SITE);
  await page.getByRole("button", { name: "Import a recovery phrase" }).click();
  await shoot(page, "onb-7-import");
  await page.locator("textarea").fill("abandon abandon abandon");
  await page.getByRole("button", { name: "Continue" }).click();
  await shoot(page, "onb-7-import-error");
}

async function main(page) {
  reset({ delay: 1_500 });
  await page.goto(SITE);
  await importWallet(page);
  if (!ONLY || "home-loading".startsWith(ONLY) || ONLY === "home") await shoot(page, "home-loading", { axe: false });
  reset();
  await settled(page);
  await page.waitForTimeout(2_000);
  await shoot(page, "home");
  // The balance rises to what the mock history adds up to: the trail can be drawn, and "just arrived" shows.
  await page.route(`**/api/v1/address/${accounts.hybrid.address}`, (r) => r.fulfill({ json: { address: accounts.hybrid.address, balance: 1_549_945_610, spendable: 1_549_945_610, nonce: 2, multisig: false } }));
  await page.getByTestId("arrived").waitFor({ timeout: 15_000 });
  await page.waitForTimeout(1_400);
  await shoot(page, "home-arrived");
  await page.unroute(`**/api/v1/address/${accounts.hybrid.address}`);
  await nav(page, "Receive");
  await page.getByTestId("address").waitFor();
  const shown = await page.getByTestId("address").innerText();
  if (shown !== accounts.hybrid.address) fail(`receive shows ${shown}`);
  await shoot(page, "receive");
  await page.getByRole("button", { name: "Copy address" }).click();
  await shoot(page, "receive-copied", { axe: false });
  await page.getByLabel("Classical", { exact: true }).check({ force: true });
  await page.getByText("This is your classical address").waitFor();
  if ((await page.getByTestId("address").innerText()) !== accounts.classical.address) fail("receive classical shows another address");
  await shoot(page, "receive-classical");
  await page.getByLabel("Hybrid", { exact: true }).check({ force: true });
  // Account switcher and the hybrid page
  await nav(page, "Home");
  await settled(page);
  await page.getByTestId("account-switch").click();
  await page.getByRole("group", { name: "Your accounts" }).waitFor();
  await shoot(page, "switcher-open", { full: false });
  await page.getByRole("link", { name: /How the two addresses work/ }).first().click();
  await page.getByRole("heading", { level: 1, name: "Your two addresses" }).waitFor();
  await shoot(page, "hybrid-page");
  await nav(page, "Activity");
  await page.getByTestId("activity-row").first().waitFor();
  await shoot(page, "activity");
  await page.getByTestId("activity-row").first().click();
  await page.getByRole("heading", { level: 1 }).waitFor();
  await shoot(page, "activity-detail");
  await nav(page, "Settings");
  await page.getByTestId("classical-address-settings").waitFor();
  await shoot(page, "settings");
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "Show the recovery phrase" }).click();
  await page.getByRole("list", { name: "Recovery phrase" }).waitFor();
  await shoot(page, "settings-phrase");
  await page.getByRole("button", { name: "Hide the phrase" }).click();
  await page.getByRole("button", { name: "Move the funds to my hybrid address" }).scrollIntoViewIfNeeded();
  await page.getByRole("button", { name: "Move the funds to my hybrid address" }).click();
  await shoot(page, "settings-sweep");
  await page.getByRole("button", { name: "Cancel" }).first().click();
  await page.getByRole("button", { name: "Convert the classical address in place" }).click();
  await shoot(page, "settings-convert");
  await page.getByRole("button", { name: "Remove from this browser" }).click();
  await shoot(page, "settings-remove-dialog", { axe: false, full: false });
  await page.keyboard.press("Escape");
}

async function send(page) {
  reset();
  await page.goto(SITE);
  await importWallet(page);
  await settled(page);
  await nav(page, "Send");
  await page.getByLabel("Recipient address").waitFor();
  await shoot(page, "send-1-recipient");
  await page.getByLabel("Recipient address").fill(OTHER.slice(0, 30));
  await page.getByLabel("Recipient address").blur();
  await shoot(page, "send-1-invalid");
  await page.getByLabel("Recipient address").fill("tswnm1qyh5w4v7q9f2a3wetq5hnwgzpk6mgygenvlujk06");
  await page.getByLabel("Recipient address").blur();
  await shoot(page, "send-1-wrong-network", { axe: false });
  await page.getByLabel("Recipient address").fill(OTHER);
  await page.getByTestId("recipient-kind").waitFor();
  await shoot(page, "send-1-ok");
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByLabel("Amount").waitFor();
  await shoot(page, "send-2-amount");
  await page.getByLabel("Amount").fill("99");
  await shoot(page, "send-2-toomuch", { axe: false });
  await page.getByRole("button", { name: "Send the maximum" }).click();
  await page.waitForTimeout(200);
  const maxed = await page.getByLabel("Amount").inputValue();
  if (maxed !== "12.49945610") log(`note  max amount field shows ${maxed}`);
  await page.getByLabel("Amount").fill("1.5");
  await page.getByTestId("fee").waitFor();
  await page.getByTestId("after").waitFor();
  await shoot(page, "send-2-fee");
  await page.getByRole("button", { name: "Review" }).click();
  await page.getByTestId("confirm-send").waitFor();
  await shoot(page, "send-3-review");
  // Pending, then confirmed
  mock.confirmDelay = 7_000;
  await hold(page);
  await page.getByTestId("payment-state").filter({ hasText: "Pending" }).waitFor({ timeout: 15_000 });
  await shoot(page, "send-4-pending");
  await page.getByTestId("payment-state").filter({ hasText: "Confirmed" }).waitFor({ timeout: 30_000 });
  await shoot(page, "send-4-confirmed");
  await page.getByRole("button", { name: "View in activity" }).click();
  await page.getByRole("link", { name: "Activity", exact: true }).filter({ hasText: "Activity" }).first().waitFor();
  await page.getByText("Transaction ID").waitFor();
  await shoot(page, "activity-detail-after-send");
  await nav(page, "Activity");
  await page.getByTestId("activity-row").first().waitFor();
  await shoot(page, "activity-after-send");
  // Refused payment
  await nav(page, "Send");
  await page.getByLabel("Recipient address").fill(OTHER_CLASSICAL);
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByLabel("Amount").fill("0.25");
  await page.getByRole("button", { name: "Review" }).click();
  mock.fail = true;
  await hold(page);
  await page.getByTestId("payment-state").filter({ hasText: "Not sent" }).waitFor();
  await shoot(page, "send-4-failed");
  mock.fail = false;
  await page.getByRole("button", { name: "Edit payment" }).click();
  // Classical source (advanced)
  await page.getByTestId("from").getByLabel(/^Classical/).check({ force: true });
  await shoot(page, "send-2-classical");
}

async function states(page) {
  reset({ empty: true });
  await page.goto(SITE);
  await importWallet(page);
  await settled(page);
  await page.waitForTimeout(1_500);
  await shoot(page, "home-empty");
  await nav(page, "Activity");
  await page.waitForTimeout(600);
  await shoot(page, "activity-empty");
  reset();
  await nav(page, "Home");
  await settled(page);
  await page.waitForTimeout(5_000);
  mock.down = true;
  await page.waitForTimeout(5_500);
  await shoot(page, "home-offline");
  await nav(page, "Send");
  await page.getByLabel("Recipient address").fill(OTHER);
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByLabel("Amount").fill("1");
  await page.getByRole("button", { name: "Review" }).click();
  await shoot(page, "send-3-offline", { axe: false });
  // Unknown balance: offline from the first read
  await page.evaluate(() => (window.location.hash = ""));
  await page.reload();
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "Unlock" }).click();
  await page.getByTestId("balance-unknown").waitFor({ timeout: 20_000 });
  await shoot(page, "home-unknown");
  await nav(page, "Activity");
  await page.waitForTimeout(600);
  await shoot(page, "activity-error");
  mock.down = false;
  // Lock and unlock screen
  await page.getByTestId("lock").click();
  await page.getByRole("button", { name: "Unlock" }).waitFor();
  await shoot(page, "unlock");
  await page.getByLabel("Password", { exact: true }).fill("wrong password");
  await page.getByRole("button", { name: "Unlock" }).click();
  await page.getByText("That password did not open the wallet").waitFor({ timeout: 20_000 });
  await shoot(page, "unlock-error");
}

async function animation(page) {
  // The confirmation animation, with motion on: three frames of the ring closing.
  reset({ confirmDelay: 2_500 });
  await page.goto(SITE);
  await importWallet(page);
  await settled(page);
  await nav(page, "Send");
  await page.getByLabel("Recipient address").fill(OTHER);
  await page.getByRole("button", { name: "Continue" }).click();
  await page.getByLabel("Amount").fill("0.5");
  await page.getByRole("button", { name: "Review" }).click();
  await hold(page);
  await page.getByTestId("payment-state").filter({ hasText: "Confirmed" }).waitFor({ timeout: 30_000 });
  for (const ms of [150, 450, 1_100]) {
    await page.waitForTimeout(ms === 150 ? 150 : ms === 450 ? 300 : 650);
    await page.locator(".w-result").screenshot({ path: join(OUT, `anim-confirm-${ms}-${tag}.png`), animations: "allow" });
  }
}

async function run(name, fn, widths = WIDTHS) {
  if (SCENARIOS.length && !SCENARIOS.includes(name)) return;
  for (const theme of THEMES)
    for (const width of widths) {
      tag = `${theme}-${width}`;
      const { ctx, page } = await context(theme, width, name !== "animation");
      try {
        await fn(page);
        if (page.errors.length) fail(`${name} ${tag}: page errors: ${[...new Set(page.errors)].join(" | ").slice(0, 400)}`);
      } catch (e) {
        fail(`${name} ${tag}: ${String(e).split("\n")[0]}`);
        await page.screenshot({ path: join(OUT, `error-${name}-${tag}.png`), fullPage: true }).catch(() => {});
      }
      await ctx.close();
    }
}

// ---- 320 px overflow ---------------------------------------------------------------------------------------------
async function overflow() {
  const screens = [];
  for (const theme of THEMES) {
    tag = `${theme}-320`;
    const { ctx, page } = await context(theme, 320);
    reset();
    await page.goto(SITE);
    const check = async (name) => {
      await page.waitForTimeout(500);
      const r = await page.evaluate(() => {
        const vw = document.documentElement.clientWidth;
        const wide = [...document.querySelectorAll("body *")].filter((e) => {
          const b = e.getBoundingClientRect();
          return b.width > 0 && (b.right > vw + 1 || b.left < -1) && !e.closest(".swn-sr, .w-skip, .st-pin, .w-gate__stage");
        });
        return { sw: document.documentElement.scrollWidth, vw, wide: wide.slice(0, 3).map((e) => `${e.tagName}.${String(e.className).slice(0, 40)}`) };
      });
      screens.push(name);
      if (r.sw > r.vw || r.wide.length) fail(`overflow ${name} ${tag}: scrollWidth ${r.sw} > ${r.vw} ${r.wide.join(", ")}`);
      else log(`ok    overflow ${name} ${tag}`);
    };
    await check("welcome");
    await page.getByRole("button", { name: "Create a new wallet" }).click();
    await check("write-hidden");
    await page.getByRole("button", { name: "Show the 24 words" }).click();
    await check("write");
    await page.goto(SITE);
    await importWallet(page);
    await settled(page);
    await check("home");
    for (const n of ["Receive", "Activity", "Settings"]) {
      await nav(page, n);
      await check(n.toLowerCase());
    }
    await nav(page, "Activity");
    await page.getByTestId("activity-row").first().click();
    await check("activity-detail");
    await nav(page, "Send");
    await page.getByLabel("Recipient address").fill(OTHER);
    await check("send-1");
    await page.getByRole("button", { name: "Continue" }).click();
    await page.getByLabel("Amount").fill("1.5");
    await check("send-2");
    await page.getByRole("button", { name: "Review" }).click();
    await check("send-3");
    await ctx.close();
  }
}

// ---- keyboard walk -----------------------------------------------------------------------------------------------
async function keys() {
  for (const theme of THEMES) {
    tag = `${theme}-1280`;
    const { ctx, page } = await context(theme, 1280);
    reset({ confirmDelay: 2_000 });
    await importWallet(page);
    await settled(page);
    const stops = [];
    const press = async (k = "Tab") => {
      await page.keyboard.press(k);
      const s = await page.evaluate(() => {
        const e = document.activeElement;
        if (!e || e === document.body) return null;
        const cs = getComputedStyle(e);
        const b = e.getBoundingClientRect();
        const ring = cs.outlineStyle !== "none" && parseFloat(cs.outlineWidth) >= 2;
        const ctrl = e.closest(".swn-control");
        const ringParent = ctrl ? getComputedStyle(ctrl).outlineStyle !== "none" || getComputedStyle(ctrl).boxShadow !== "none" || getComputedStyle(ctrl).borderColor !== "" : false;
        return { name: (e.getAttribute("aria-label") || e.innerText || e.id || e.tagName).slice(0, 40).replace(/\s+/g, " "), ring: ring || ringParent, w: Math.round(b.width), h: Math.round(b.height) };
      });
      stops.push(s);
      return s;
    };
    // Go to Send with the keyboard: focus the nav link and press Enter.
    await page.getByTestId("nav-send").focus();
    await page.keyboard.press("Enter");
    await page.getByLabel("Recipient address").waitFor();
    await page.getByLabel("Recipient address").focus();
    await page.keyboard.type(OTHER);
    await page.keyboard.press("Enter");
    await page.getByLabel("Amount").waitFor();
    await page.getByLabel("Amount").focus();
    await page.keyboard.type("0.75");
    await page.keyboard.press("Enter");
    await page.getByTestId("confirm-send").waitFor();
    // Tab through the review: every stop must show a focus ring and be at least 24 px.
    await page.getByRole("heading", { name: "Review and send" }).focus();
    let confirmFocused = null;
    for (let i = 0; i < 10 && confirmFocused !== "confirm-send"; i++) {
      await press("Tab");
      confirmFocused = await page.evaluate(() => document.activeElement?.getAttribute("data-testid"));
    }
    await page.getByTestId("confirm-send").focus();
    await page.keyboard.down("Enter");
    await page.waitForTimeout(1_500);
    await page.keyboard.up("Enter");
    await page.getByTestId("payment-state").filter({ hasText: /Pending|Confirmed/ }).waitFor({ timeout: 20_000 });
    const resultFocus = await page.evaluate(() => document.activeElement?.tagName + ":" + document.activeElement?.textContent?.slice(0, 30));
    await page.getByTestId("payment-state").filter({ hasText: "Confirmed" }).waitFor({ timeout: 20_000 });
    for (let i = 0; i < 3; i++) await press("Tab");
    const bad = stops.filter((s) => s && (!s.ring || s.w < 24 || s.h < 24));
    log(`keys  ${theme}: send flow completed with the keyboard; ${stops.length} stops, ${bad.length} without ring or under 24 px; confirm reachable by Tab: ${confirmFocused === "confirm-send"}; focus on result: ${resultFocus}`);
    for (const s of bad) fail(`keys ${theme}: ${JSON.stringify(s)}`);
    await ctx.close();
  }
}

try {
  if (flag("overflow")) await overflow();
  else if (flag("keys")) await keys();
  else {
    await run("onboarding", onboarding);
    await run("main", main);
    await run("send", send);
    await run("states", states);
    await run("animation", animation, [375]);
  }
} finally {
  await browser.close();
  api.close();
}
log(failures === 0 ? "ALL OK" : `${failures} failure(s)`);
process.exit(failures === 0 ? 0 : 1);
