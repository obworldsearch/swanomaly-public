// Seal Collection exports (§17.3): standalone SVG, the A3 poster (height, date and family only).
import assert from "node:assert/strict";
import { test } from "node:test";

import { renderSvg, sealParams } from "@swanomaly/seal";

import { A3, fileName, posterSvg, standaloneSvg, svgDataUrl } from "../src/seal-export.ts";

const seal = renderSvg(sealParams("ab".repeat(32), 1234, 1011), 1024);

test("the standalone SVG keeps the seal and declares XML", () => {
  const svg = standaloneSvg(seal, 1024);
  assert.match(svg, /^<\?xml version="1.0" encoding="UTF-8"\?>\n<svg xmlns="http:\/\/www.w3.org\/2000\/svg"/);
  assert.ok(svg.includes(seal));
});

test("the A3 poster is 297 × 420 mm and carries the height, date and family only", () => {
  const svg = posterSvg(seal, { height: 1234, date: "2027-01-15", family: "Atmosphere & <weather>" });
  assert.match(svg, new RegExp(`width="${A3.width}mm" height="${A3.height}mm" viewBox="0 0 297 420"`));
  assert.match(svg, />Block 1,234</);
  assert.match(svg, />2027-01-15</);
  assert.match(svg, />ATMOSPHERE &amp; &lt;WEATHER&gt;</, "escaped");
  // The seal is placed once, at its poster position, without its own pixel size.
  const placed = svg.match(/<svg [^>]*x="38.5" y="58" width="220" height="220"/g);
  assert.equal(placed?.length, 1);
  assert.doesNotMatch(svg, /width="1024"/);
  // Nothing else: no address, no hash, no reward.
  assert.doesNotMatch(svg, /swnm1|(ab){4}|SWNM/i);
});

test("data URLs and file names are safe", () => {
  assert.match(svgDataUrl("<svg/>"), /^data:image\/svg\+xml;base64,/);
  assert.equal(fileName("swanomaly-seal", 12, "../x y"), "swanomaly-seal-12-..-x-y");
});
