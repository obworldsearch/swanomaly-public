// The web wallet as a person uses it, against a real local devnet (not the mock of wallet-web-shots.mjs): create a wallet, receive,
// send, come back after a reload, restore from the recovery phrase in another browser, lose and find the network, and open a
// wallet on the servers of another network. DEVNET ONLY: the funds come from the public devnet faucet, the wallet is made here and
// thrown away, and its recovery phrase is never printed.
// Needs: a devnet with its public API, and the web wallet built and started against it, for devnet and (optional) for testnet:
//   SWANOMALY_API=<api> SWANOMALY_NETWORK=devnet  next start -p 3300
//   SWANOMALY_API=<api> SWANOMALY_NETWORK=testnet next start -p 3301
//   node tools/wallet-web-journey.mjs <api> [wallet=http://localhost:3300] [testnet wallet=http://localhost:3301]
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { CHAIN_ID, addressBytes, decodeAddress, encodeAddress, keyPairOf, minimumFee, signTransfer, taggedHash, toHex } from "../packages/wallet/src/index.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const { chromium } = createRequire(join(HERE, "acceptance", "package.json"))("playwright-core");
const [API, WALLET = "http://localhost:3300", OTHER_WALLET = "http://localhost:3301"] = process.argv.slice(2);
if (!API) throw new Error("usage: node tools/wallet-web-journey.mjs <api> [wallet] [testnet wallet]");
const PASSWORD = "journey-test-vault-password";
const WAIT = 10 * 60_000; // a devnet block can take a few minutes on a slow machine
let failures = 0;
const check = (ok, text) => {
  console.log(`${ok ? "OK  " : "FAIL"}  ${text}`);
  if (!ok) failures++;
};

async function faucetPays(to, cygnets) {
  const faucet = keyPairOf(taggedHash("swanomaly/devnet/key", new Uint8Array([...new TextEncoder().encode("faucet"), 0])));
  const sender = addressBytes(faucet.publicKey);
  const account = await (await fetch(`${API}/v1/address/${encodeAddress(sender, "devnet")}`)).json();
  const draft = { chainId: CHAIN_ID.devnet, sender, nonce: BigInt(account.nonce), to: decodeAddress(to, "devnet"), amount: cygnets, memo: new Uint8Array() };
  const r = await fetch(`${API}/v1/tx`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ raw: toHex(signTransfer({ ...draft, fee: minimumFee(draft) }, faucet)) }) });
  if (!r.ok) throw new Error(`faucet: ${r.status} ${await r.text()}`);
}

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH ?? "/usr/bin/chromium", args: ["--no-sandbox"] });
const errors = [];
async function open(base = WALLET) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, reducedMotion: "reduce" });
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(base);
  return page;
}
const button = (page, name) => page.getByRole("button", { name, exact: true });
const nav = (page, label) => page.getByRole("navigation", { name: "Wallet" }).getByRole("link", { name: label, exact: true }).click();
const balance = async (page) => (await page.getByTestId("balance").first().innerText()).replace(/\s+/g, " ").trim();
async function protect(page) {
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.getByLabel("Password again").fill(PASSWORD);
  await button(page, "Use this password").click();
  await page.getByRole("navigation", { name: "Wallet" }).waitFor({ timeout: 60_000 });
}
async function importWallet(page, phrase) {
  await button(page, "Import a recovery phrase").click();
  await page.locator("textarea").fill(phrase);
  await button(page, "Continue").click();
  await protect(page);
}
async function receiveAddress(page) {
  await nav(page, "Receive");
  await page.getByTestId("address").waitFor();
  return (await page.getByTestId("address").innerText()).replace(/\s+/g, "");
}
async function hold(page) {
  const b = page.getByTestId("confirm-send");
  await b.scrollIntoViewIfNeeded();
  const box = await b.boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(1_500);
  await page.mouse.up();
}
const homeShows = (page, pattern) =>
  page
    .waitForFunction((source) => new RegExp(source).test(document.querySelector('[data-testid="balance"]')?.textContent?.replace(/\s+/g, "") ?? ""), pattern, { timeout: WAIT })
    .then(() => true, () => false);

try {
  // 1. Create.
  const page = await open();
  await button(page, "Create a new wallet").click();
  await button(page, "Show the 24 words").click();
  const words = (await page.getByRole("list", { name: "Recovery phrase" }).locator("li").allInnerTexts()).map((w) => w.replace(/^\s*\d+\s*/, "").trim());
  check(words.length === 24, "create: 24 words are shown");
  await page.getByLabel("I wrote down all 24 words, in order.").check({ force: true });
  await button(page, "Continue").click();
  for (const label of await page.locator("label.swn-label").allInnerTexts()) {
    const n = Number(/Word (\d+)/.exec(label)?.[1]);
    await page.getByLabel(`Word ${n}`, { exact: true }).fill(words[n - 1]);
  }
  await button(page, "Continue").click();
  await protect(page);
  check(true, "create: the phrase is checked and the wallet is protected by a password");

  // 2. Receive.
  const address = await receiveAddress(page);
  check(address.startsWith("dswnm1"), `receive: a devnet address is shown (${address.slice(0, 14)}…)`);
  await faucetPays(address, 5n * 100_000_000n);
  await nav(page, "Home");
  check(await homeShows(page, "^\\D*5[.,]"), "receive: the balance shows the 5 SWNM once a block holds them");

  // 3. Send.
  const other = encodeAddress(new Uint8Array([1, ...crypto.getRandomValues(new Uint8Array(20))]), "devnet");
  await nav(page, "Send");
  await page.getByLabel("Recipient address").fill(other);
  await page.getByTestId("recipient-kind").waitFor();
  await button(page, "Continue").click();
  await page.getByLabel("Amount").fill("1.5");
  await page.getByTestId("fee").waitFor();
  await button(page, "Review").click();
  await hold(page);
  const state = page.getByTestId("payment-state");
  await state.waitFor({ timeout: 30_000 });
  await page.waitForFunction(() => document.querySelector('[data-testid="payment-state"]')?.getAttribute("data-state") === "confirmed", null, { timeout: WAIT });
  check(true, "send: 1.5 SWNM goes from pending to confirmed");
  const got = await (await fetch(`${API}/v1/address/${other}`)).json();
  check(got.balance === 150_000_000, `send: the recipient holds exactly 1.5 SWNM on the chain (${got.balance} cygnets)`);
  await nav(page, "Activity");
  await page.getByTestId("activity-row").nth(1).waitFor({ timeout: 30_000 });
  check(true, "history: the payment received and the payment sent are both listed");

  // 4. Come back after a reload: the vault asks for the password.
  await nav(page, "Home");
  const before = await balance(page);
  await page.reload();
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.keyboard.press("Enter");
  await page.getByRole("navigation", { name: "Wallet" }).waitFor({ timeout: 60_000 });
  await nav(page, "Home");
  check(await homeShows(page, "^\\D*3[.,]"), `reload: unlocked with the password, the balance is back (${before})`);

  // 5. The network goes away and comes back.
  await page.route("**/api/v1/**", (route) => route.abort());
  const lost = page.getByText(/cannot reach the network/).first();
  check(await lost.waitFor({ timeout: 30_000 }).then(() => true, () => false), "offline: the wallet says it cannot reach the network");
  await page.unroute("**/api/v1/**");
  check(await lost.waitFor({ state: "hidden", timeout: 30_000 }).then(() => true, () => false), "offline: the message goes when the network is back");

  // 6. Restore in another browser.
  const second = await open();
  await importWallet(second, words.join(" "));
  check((await receiveAddress(second)) === address, "restore: the phrase gives the same address in an empty browser");
  await nav(second, "Home");
  check(await homeShows(second, "^\\D*3[.,]"), `restore: same balance (${await balance(second)})`);

  // 7. A testnet wallet on servers of another network.
  if (await fetch(OTHER_WALLET).then((r) => r.ok, () => false)) {
    const third = await open(OTHER_WALLET);
    await importWallet(third, words.join(" "));
    const said = third.getByText(/another network than this wallet/).first();
    check(await said.waitFor({ timeout: 30_000 }).then(() => true, () => false), "other network: the wallet says the server is on another network");
  } else console.log("SKIP  other network: no testnet wallet is running");
  check(errors.length === 0, `no page error (${errors.slice(0, 3).join(" | ")})`);
} finally {
  await browser.close();
}
console.log(failures === 0 ? "ALL PASSED" : `${failures} FAILED`);
process.exit(failures === 0 ? 0 : 1);
