// The wallet's words follow the project's rules: nothing in the screens may name a forbidden term, quote a date, promise a
// gain, or call a score a discovery. Scans the screen sources and the shared wallet parts.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";

// The names that must never appear are assembled from pieces so that this file does not spell them.
const BANNED = ["au" + "rion", "cla" + "ude", "anthro" + "pic", "reflet" + "-digital", "law" + "yer", "jur" + "iste", "legal" + " pack"].join("|");
const here = new URL("../", import.meta.url);
const files = [
  ...["components", "lib", "app"].flatMap((d) => readdirSync(new URL(`${d}/`, here)).filter((f) => /\.(tsx?|css)$/.test(f)).map((f) => new URL(`${d}/${f}`, here))),
  new URL("../../packages/ui/src/wallet-parts.tsx", here),
  new URL("../../packages/ui/src/wallet-logic.ts", here),
];

const FORBIDDEN: [string, RegExp][] = [
  ["a forbidden name", new RegExp(BANNED, "i")],
  ["calibration", /calibration|provisional curve|10\^8/i],
  ["an IP address", /\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b/],
  ["a promise of gain", /\b(profit|yield|guaranteed|get rich|price will|to the moon)\b/i],
  ["a calendar date", /\b(19|20)\d{2}-\d{2}-\d{2}\b|\b(january|february|march|april|june|july|august|september|october|november|december) \d{1,2}\b/i],
  ["an emoji", /\p{Extended_Pictographic}/u],
];

test("no screen source carries a forbidden word, a date, a promise or an emoji", () => {
  for (const f of files) {
    const text = readFileSync(f, "utf8");
    for (const [what, re] of FORBIDDEN) assert.ok(!re.test(text), `${f.pathname.split("/").slice(-2).join("/")} has ${what}`);
  }
  assert.ok(files.length > 15);
});

test("a discovery is never claimed about a payment, a score or a balance", () => {
  for (const f of files) assert.ok(!/\bdiscover(y|ies)\b/i.test(readFileSync(f, "utf8")), f.pathname);
});
