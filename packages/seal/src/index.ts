// @swanomaly/seal — the Generative Wax Seal of §16.8 (ADR 0040).
//
// seed = BLAKE3("swanomaly/v1/seal", block hash) in key-derivation mode, the protocol's tagged hash
// (`swanomaly_primitives::hash::tagged_hash`). Lobes = 7 + (seed[0] mod 6). Outline irregularity at
// most 6 % from seed[1..8]. Guilloche rosettes from seed[9..24]. Wax colour from the table's domain
// group with a lightness jitter of at most ±4 % (seed[25]). A double rim carries the height; the
// centre carries the family (its sigil once the brand assets land, §16.2).
//
// `sealParams` is the single source of truth: every renderer (SVG here, WebGL on the web, Skia on
// mobile) draws the same integer parameters, so the same hash gives the same seal everywhere.
import { blake3 } from "@noble/hashes/blake3.js";

/** The 29 families in protocol order (ordinal = table id / 1000), with their domain group. */
export const FAMILIES: ReadonlyArray<readonly [code: string, group: Group]> = [
  ["ATM", "earth"], ["CLI", "earth"], ["HYD", "water"], ["OCE", "water"], ["CRY", "earth"],
  ["GEO", "earth"], ["FIR", "earth"], ["SPA", "space"], ["SWX", "space"], ["ENE", "energy"],
  ["INF", "infrastructure"], ["TRN", "infrastructure"], ["TEL", "infrastructure"],
  ["CYB", "infrastructure"], ["FIN", "economy"], ["SOC", "economy"], ["HEA", "life"],
  ["BIO", "life"], ["AGR", "life"], ["IND", "energy"], ["MAT", "energy"], ["CHE", "energy"],
  ["PHY", "science"], ["MTH", "science"], ["AIS", "science"], ["INS", "economy"],
  ["LOG", "infrastructure"], ["URB", "infrastructure"], ["ALF", "science"],
];

export type Group = "earth" | "water" | "space" | "infrastructure" | "energy" | "economy" | "life" | "science";

/** Wax colours by domain group (§16.3; design tokens `color.wax.*`). */
export const WAX: Readonly<Record<Group, string>> = {
  earth: "#9E2B25",
  water: "#1F4E79",
  space: "#5B3F8C",
  infrastructure: "#A4552C",
  energy: "#B8741A",
  economy: "#2E6B4F",
  life: "#8E3B5B",
  science: "#4A4E57",
};

/** One guilloche rosette. */
export interface Rosette {
  /** Petals, 5 to 16. */
  petals: number;
  /** Radius in thousandths of the seal radius, 180 to 400. */
  radius: number;
  /** Petal depth in thousandths, 300 to 800. */
  depth: number;
  /** Rotation in 1/256 turns. */
  rotation: number;
}

/** Everything a renderer needs, as integers. */
export interface SealParams {
  /** The seed, hex. */
  seed: string;
  height: number;
  family: string;
  group: Group;
  /** 7 to 12. */
  lobes: number;
  /** Eight outline harmonics: amplitude in 1/255 of 0.75 % each (sum ≤ 6 %) and phase in 1/256 turns. */
  irregularity: ReadonlyArray<readonly [amplitude: number, phase: number]>;
  rosettes: readonly Rosette[];
  /** Lightness jitter in tenths of a percent, −40 to +40. */
  lightnessJitter: number;
  /** The wax colour after the jitter, #RRGGBB. */
  wax: string;
}

const TAG = "swanomaly/v1/seal";

function bytesOfHex(hex: string): Uint8Array {
  if (!/^[0-9a-fA-F]{64}$/.test(hex)) throw new Error("a block hash is 64 hex characters");
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) out[i] = Number.parseInt(hex.slice(2 * i, 2 * i + 2), 16);
  return out;
}

const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

/** The seal seed: the protocol's tagged hash of the block hash. */
export function sealSeed(blockHash: string): Uint8Array {
  return blake3(bytesOfHex(blockHash), { context: new TextEncoder().encode(TAG) });
}

/** HSL lightness shift of a #RRGGBB colour by `tenths` of a percent. */
export function shiftLightness(hex: string, tenths: number): string {
  const n = Number.parseInt(hex.slice(1), 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => v / 255) as [number, number, number];
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  let h = 0;
  let s = 0;
  const l0 = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l0 > 0.5 ? d / (2 - max - min) : d / (max + min);
    h = max === r ? (g - b) / d + (g < b ? 6 : 0) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    h /= 6;
  }
  const l = Math.min(1, Math.max(0, l0 + tenths / 1000));
  const hue = (p: number, q: number, t: number) => {
    const u = t < 0 ? t + 1 : t > 1 ? t - 1 : t;
    if (u < 1 / 6) return p + (q - p) * 6 * u;
    if (u < 1 / 2) return q;
    if (u < 2 / 3) return p + (q - p) * (2 / 3 - u) * 6;
    return p;
  };
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const rgb = s === 0 ? [l, l, l] : [hue(p, q, h + 1 / 3), hue(p, q, h), hue(p, q, h - 1 / 3)];
  return "#" + rgb.map((v) => Math.round(v * 255).toString(16).padStart(2, "0")).join("").toUpperCase();
}

/** The seal of a block. */
export function sealParams(blockHash: string, height: number, tableId: number): SealParams {
  // The height is printed into the SVG that the apps insert as markup: an API that sent a string there would put markup in the page (review
  // 2026-12-19, F8). Only a block height passes.
  if (!Number.isSafeInteger(height) || height < 0) throw new Error("a seal needs a block height");
  const seed = sealSeed(blockHash);
  const b = (i: number) => seed[i] ?? 0;
  const family = FAMILIES[Math.floor(tableId / 1000) - 1];
  if (!family) throw new Error(`table ${tableId} has no family`);
  const [code, group] = family;
  const irregularity = Array.from({ length: 8 }, (_, k) => [b(1 + k), b((24 + k) % 32)] as const);
  const rosettes = Array.from({ length: 4 }, (_, r) => {
    const o = 9 + 4 * r;
    return {
      petals: 5 + (b(o) % 12),
      radius: 180 + Math.floor((b(o + 1) * 220) / 255),
      depth: 300 + Math.floor((b(o + 2) * 500) / 255),
      rotation: b(o + 3),
    };
  });
  const lightnessJitter = Math.round(((b(25) - 127.5) * 40) / 127.5);
  return {
    seed: toHex(seed),
    height,
    family: code,
    group,
    lobes: 7 + (b(0) % 6),
    irregularity,
    rosettes,
    lightnessJitter,
    wax: shiftLightness(WAX[group], lightnessJitter),
  };
}

/** Outline radius at angle `t` (radians), as a fraction of the seal radius. */
export function outlineRadius(p: SealParams, t: number): number {
  const lobe = 0.93 + 0.07 * Math.cos(p.lobes * t);
  const irr = p.irregularity.reduce(
    (acc, [a, ph], k) => acc + ((a / 255) * 0.0075) * Math.sin((k + 2) * t + (ph / 256) * 2 * Math.PI),
    0,
  );
  return lobe * (1 + irr);
}

const f = (x: number) => (Math.round(x * 100) / 100).toFixed(2);

function polar(cx: number, cy: number, r: number, t: number): string {
  return `${f(cx + r * Math.cos(t))} ${f(cy + r * Math.sin(t))}`;
}

/** SVG path of the outline, centred at (c, c) with radius `r`. */
export function outlinePath(p: SealParams, c: number, r: number, steps = 360): string {
  const pts = Array.from({ length: steps }, (_, i) => polar(c, c, r * outlineRadius(p, (2 * Math.PI * i) / steps), (2 * Math.PI * i) / steps));
  return `M${pts.join("L")}Z`;
}

/** SVG path of one rosette (a rose curve around the centre). */
export function rosettePath(ro: Rosette, c: number, r: number, steps = 720): string {
  const rot = (ro.rotation / 256) * 2 * Math.PI;
  const base = (r * ro.radius) / 1000;
  const depth = ro.depth / 1000;
  const pts = Array.from({ length: steps }, (_, i) => {
    const t = (2 * Math.PI * i) / steps;
    return polar(c, c, base * (1 - depth / 2 + (depth / 2) * Math.cos(ro.petals * t)), t + rot);
  });
  return `M${pts.join("L")}Z`;
}

/** The seal as a standalone SVG document of `size` pixels. */
export function renderSvg(p: SealParams, size = 512): string {
  const c = size / 2;
  const r = size * 0.46;
  const rim1 = r * 0.78;
  const rim2 = r * 0.7;
  // Engraving reads as a lighter relief on the wax (embossed light comes from the WebGL normal map).
  const engrave = shiftLightness(p.wax, 220);
  const shadow = shiftLightness(p.wax, -100);
  const rosettes = p.rosettes
    .map((ro) => `<path d="${rosettePath(ro, c, rim2 * 0.92)}" fill="none" stroke="${engrave}" stroke-width="${f(size / 400)}" opacity="0.6"/>`)
    .join("");
  const label = `${p.height} · ${p.family} · ${p.height} · ${p.family}`;
  return [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}" width="${size}" height="${size}" role="img" aria-label="Seal of block ${p.height}">`,
    `<defs><path id="rim" d="M${f(c - (rim1 + rim2) / 2)} ${f(c)}a${f((rim1 + rim2) / 2)} ${f((rim1 + rim2) / 2)} 0 1 1 ${f(rim1 + rim2)} 0a${f((rim1 + rim2) / 2)} ${f((rim1 + rim2) / 2)} 0 1 1 ${f(-(rim1 + rim2))} 0"/></defs>`,
    `<path d="${outlinePath(p, c, r)}" fill="${p.wax}"/>`,
    `<path d="${outlinePath(p, c, r * 0.985)}" fill="none" stroke="${shadow}" stroke-width="${f(size / 90)}" opacity="0.5"/>`,
    `<circle cx="${f(c)}" cy="${f(c)}" r="${f(rim1)}" fill="none" stroke="${engrave}" stroke-width="${f(size / 256)}"/>`,
    `<circle cx="${f(c)}" cy="${f(c)}" r="${f(rim2)}" fill="none" stroke="${engrave}" stroke-width="${f(size / 256)}"/>`,
    `<text font-family="serif" font-size="${f(size / 28)}" fill="${engrave}" letter-spacing="${f(size / 128)}"><textPath href="#rim">${label}</textPath></text>`,
    rosettes,
    `<text x="${f(c)}" y="${f(c + size / 40)}" text-anchor="middle" font-family="serif" font-size="${f(size / 9)}" fill="${engrave}">${p.family}</text>`,
    `</svg>`,
  ].join("");
}
