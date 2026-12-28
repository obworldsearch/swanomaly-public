// What the scenes are made of: pure functions from chain data to positions. No drawing here, so all of it is tested without a browser.
import type { Shape } from "./engine.ts";
import { clamp, COLD, mix, PAPER, random, type Rgb, rgb, sub, TAU, type V3 } from "./math.ts";

const COUNT = 26_000;

type Put = (x: number, y: number, z: number, c: Rgb, alpha: number, size: number) => void;

/** Fills a shape; the particles left over become a faint far haze, so that every shape has the same number of them. */
export function shape(fill: (put: Put, rnd: () => number, count: number) => void, wave = 0): Shape {
  const rnd = random(7);
  const p = new Float32Array(COUNT * 3);
  const c = new Float32Array(COUNT * 4);
  const s = new Float32Array(COUNT);
  let i = 0;
  const put: Put = (x, y, z, col, a, size) => {
    if (i >= COUNT) return;
    p[i * 3] = x;
    p[i * 3 + 1] = y;
    p[i * 3 + 2] = z;
    c[i * 4] = col[0];
    c[i * 4 + 1] = col[1];
    c[i * 4 + 2] = col[2];
    c[i * 4 + 3] = a;
    s[i++] = size;
  };
  fill(put, rnd, COUNT);
  while (i < COUNT) {
    const a = rnd() * TAU;
    const R = 4 + rnd() * 7;
    const z = rnd() * 2 - 1;
    const q = Math.sqrt(1 - z * z);
    put(R * q * Math.cos(a), R * z * 0.7, R * q * Math.sin(a), PAPER, 0.1 + rnd() * 0.25, 0.012 + rnd() * 0.012);
  }
  return { p, c, s, wave };
}

/** Where the anomaly sits beside the bell curve, as in the logo. */
export const LOGO_DOT: V3 = [2.5, 1, 0];

/** The bell curve of the logo, turned into a landscape. */
export const bell = (): Shape =>
  shape((put, rnd) => {
    for (let r = 0; r < 104; r++) {
      const R = (r / 103) ** 1.2 * 5;
      const n = Math.round(30 + r * 4.1);
      const y = 2.5 * Math.exp((-R * R) / (2 * 0.56 * 0.56)) - 1.25;
      for (let k = 0; k < n; k++) {
        const a = (k / n) * TAU + r * 0.37;
        put(R * Math.cos(a), y + (rnd() - 0.5) * 0.015, R * Math.sin(a), PAPER, 0.3 + 0.7 * Math.exp((-R * R) / 1.3) - 0.055 * R, 0.021);
      }
    }
  }, 1);

/** Two keys, one seal: a ring for each signature, linked so that neither comes free without the other. */
export const seal = (): Shape =>
  shape((put) => {
    const LINES = 26;
    const STEPS = 400;
    const second = rgb("#7fe0c3");
    for (const ring of [0, 1])
      for (let l = 0; l < LINES; l++)
        for (let k = 0; k < STEPS; k++) {
          const a = (k / STEPS) * TAU;
          const b = (l / LINES) * TAU + a * 2;
          const R = 1.3 + 0.3 * Math.cos(b);
          const t = 0.3 * Math.sin(b);
          const x = R * Math.cos(a);
          const light = 0.2 + 0.5 * (0.5 + 0.5 * Math.cos(b - 0.8));
          if (ring) put(x + 0.65, t, R * Math.sin(a), second, light, 0.014);
          else put(x - 0.65, R * Math.sin(a), t, PAPER, light, 0.014);
        }
    for (let r = 0; r < 30; r++)
      for (let k = 0; k < 120; k++) {
        const R = 0.6 + r * 0.13;
        const a = (k / 120) * TAU + r * 0.1;
        put(R * Math.cos(a), -2, R * Math.sin(a), PAPER, 0.26 * Math.exp(-R * 0.45), 0.013);
      }
  });

export const haze = (): Shape => shape(() => undefined);

const CUBE = 1.12;
/** The dust on the edges of a block, and the floor under it. */
export const cubeFrame = (): Shape =>
  shape((put, rnd) => {
    for (let i = 0; i < 4200; i++) {
      const ax = i % 3;
      const q: [number, number, number] = [0, 0, 0];
      q[ax] = (rnd() * 2 - 1) * CUBE;
      q[(ax + 1) % 3] = rnd() < 0.5 ? CUBE : -CUBE;
      q[(ax + 2) % 3] = rnd() < 0.5 ? CUBE : -CUBE;
      put(q[0], q[1], q[2], PAPER, 0.5, 0.011);
    }
    for (let r = 0; r < 46; r++)
      for (let k = 0; k < 130; k++) {
        const R = 1.75 + r * 0.085;
        const a = (k / 130) * TAU + r * 0.1;
        put(R * Math.cos(a), -1.3, R * Math.sin(a), PAPER, 0.34 * Math.exp(-(R - 1.6) * 0.55), 0.013);
      }
  }, 0.5);

/** The twelve edges of a block. */
export function cubeEdges(): [V3, V3][] {
  const out: [V3, V3][] = [];
  for (let ax = 0; ax < 3; ax++)
    for (const a of [-CUBE, CUBE])
      for (const b of [-CUBE, CUBE]) {
        const p: [number, number, number] = [0, 0, 0];
        const q: [number, number, number] = [0, 0, 0];
        p[ax] = -CUBE;
        q[ax] = CUBE;
        p[(ax + 1) % 3] = q[(ax + 1) % 3] = a;
        p[(ax + 2) % 3] = q[(ax + 2) % 3] = b;
        out.push([p, q]);
      }
  return out;
}

/** The floor and the dust around the chain. */
export const chainDust = (): Shape =>
  shape((put, rnd) => {
    for (let r = 0; r < 70; r++)
      for (let k = 0; k < 150; k++) {
        const R = 0.3 + r * 0.075;
        const a = (k / 150) * TAU;
        put(R * Math.cos(a), -3.42, R * Math.sin(a), PAPER, 0.3 * Math.exp(-Math.abs(R - 2) * 0.6), 0.013);
      }
    for (let i = 0; i < 1500; i++) {
      const a = rnd() * TAU;
      const R = 2.8 + rnd() * 1.6;
      put(R * Math.cos(a), rnd() * 7 - 3.4, R * Math.sin(a), PAPER, 0.1 + rnd() * 0.3, 0.013);
    }
  });

const PER_TURN = 42;

export interface BlockPlace {
  angle: number;
  /** Length of the piece: how many shares the block paid. */
  length: number;
  p: V3;
  ends: [V3, V3];
}

/** Where block `i` of `n` stands on the spiral. The longer it is, the more shares it paid. */
export function blockPlace(i: number, n: number, shares: number, most: number): BlockPlace {
  const angle = (i / PER_TURN) * TAU;
  const y = (n > 1 ? i / (n - 1) - 0.5 : 0) * 6.4;
  const length = 0.1 + 1.15 * (most > 0 ? shares / most : 0) ** 0.62;
  const at = (R: number): V3 => [Math.sin(angle) * R, y, Math.cos(angle) * R];
  return { angle, length, p: at(1.5 + length / 2), ends: [at(1.5), at(1.5 + length)] };
}

export interface Ball {
  p: V3;
  r: number;
}

/** Spheres whose volumes follow the values (largest first), pushed together without overlapping. */
export function pack(values: readonly number[]): Ball[] {
  const rnd = random(5);
  const most = values[0] ?? 0;
  // The largest sphere, smaller when many are as large as it is, so the crowd keeps its size.
  const top = most > 0 ? Math.min(1.2, 2 / Math.cbrt(values.reduce((s, v) => s + Math.max(0, v), 0) / most)) : 1.2;
  const L = values.map((v, i) => {
    const r = Math.max(0.085, top * Math.cbrt(most > 0 ? Math.max(0, v) / most : 0));
    const t = i * 2.4;
    const R = i ? 1.2 + i * 0.06 : 0;
    return { r, p: [R * Math.cos(t), (rnd() - 0.5) * 1.6, R * Math.sin(t)] as [number, number, number] };
  });
  const rounds = L.length > 90 ? 160 : 420;
  for (let k = 0; k < rounds; k++) {
    for (const b of L) for (let j = 0; j < 3; j++) b.p[j]! *= j === 1 ? 0.982 : 0.989;
    for (let i = 0; i < L.length; i++)
      for (let j = i + 1; j < L.length; j++) {
        const a = L[i]!;
        const b = L[j]!;
        const d = sub(b.p, a.p);
        const l = Math.hypot(d[0], d[1], d[2]) || 0.01;
        const gap = a.r + b.r + 0.06 - l;
        if (gap <= 0) continue;
        const w = b.r ** 2 / (a.r ** 2 + b.r ** 2);
        for (let q = 0; q < 3; q++) {
          a.p[q]! -= (d[q]! / l) * gap * w * 0.9;
          b.p[q]! += (d[q]! / l) * gap * (1 - w) * 0.9;
        }
      }
  }
  if (L.length === 0) return [];
  const mid = [0, 1, 2].map((q) => {
    const v = L.map((b) => b.p[q]!);
    return (Math.min(...v) + Math.max(...v)) / 2;
  });
  return L.map((b) => ({ r: b.r, p: [b.p[0] - mid[0]!, b.p[1] - mid[1]!, b.p[2] - mid[2]!] }));
}

/** The spheres, made of dust lit from one side. */
export const people = (balls: readonly Ball[]): Shape =>
  shape((put, _rnd, count) => {
    const area = balls.reduce((s, b) => s + b.r * b.r, 0) || 1;
    const total = (count - 1200) * 0.97;
    for (const b of balls) {
      const n = Math.max(46, Math.round((total * b.r * b.r) / area));
      for (let k = 0; k < n; k++) {
        const z = 1 - (2 * (k + 0.5)) / n;
        const q = Math.sqrt(1 - z * z);
        const a = k * 2.399963;
        const light = q * Math.cos(a) * -0.4 + z * 0.7 + q * Math.sin(a) * 0.58;
        put(b.p[0] + b.r * q * Math.cos(a), b.p[1] + b.r * z, b.p[2] + b.r * q * Math.sin(a), PAPER, 0.1 + 0.85 * Math.max(0, light), 0.015);
      }
    }
  });

/** A model as the chain holds it: `hidden` 0 is a single layer. Order: w1 (hidden rows of dim), b1, w2, b2. */
export interface Weights {
  dim: number;
  hidden: number;
  weights: readonly number[];
}

export interface NetNode {
  p: V3;
  r: number;
  /** 0: input. 1: hidden unit. 2: answer. */
  layer: 0 | 1 | 2;
}
export interface NetEdge {
  a: V3;
  b: V3;
  /** Between -1 and 1: the weight over the strongest one of its layer. */
  w: number;
}

/** `place(u, x, y)` puts a node on the way from the inputs (u = 0) to the answer (u = 1). */
export function net(m: Weights, place: (u: number, x: number, y: number) => V3): { nodes: NetNode[]; edges: NetEdge[] } {
  const d = m.dim;
  const h = m.hidden;
  const strongest = (a: readonly number[]) => a.reduce((s, v) => Math.max(s, Math.abs(v)), 0) || 1;
  const disc = (n: number, R: number): [number, number][] =>
    Array.from({ length: n }, (_, i) => {
      if (n > 14) {
        const r = R * Math.sqrt((i + 0.5) / n);
        return [r * Math.cos(i * 2.39996), r * Math.sin(i * 2.39996)];
      }
      const a = (i / n) * TAU + 0.3;
      return [R * 0.62 * Math.cos(a), R * 0.62 * Math.sin(a)];
    });
  const inputs = disc(d, d > 14 ? 1.05 : 0.8).map((q) => place(0, q[0], q[1]));
  const units = disc(h, 0.62).map((q) => place(0.55, q[0], q[1]));
  const answer = place(1, 0, 0);
  const nodes: NetNode[] = [
    ...inputs.map((p) => ({ p, r: d > 14 ? 0.028 : 0.045, layer: 0 as const })),
    ...units.map((p) => ({ p, r: 0.05, layer: 1 as const })),
    { p: answer, r: 0.085, layer: 2 },
  ];
  const edges: NetEdge[] = [];
  if (h > 0) {
    const w1 = m.weights.slice(0, h * d);
    const w2 = m.weights.slice(h * d + h, h * d + 2 * h);
    const m1 = strongest(w1);
    const m2 = strongest(w2);
    w1.forEach((v, i) => edges.push({ a: inputs[i % d]!, b: units[Math.floor(i / d)]!, w: v / m1 }));
    w2.forEach((v, i) => edges.push({ a: units[i]!, b: answer, w: v / m2 }));
  } else {
    const w = m.weights.slice(0, d);
    const most = strongest(w);
    w.forEach((v, i) => edges.push({ a: inputs[i]!, b: answer, w: v / most }));
  }
  return { nodes, edges };
}

/** Petal `i` of `n`: the models stand in a ring and their answers meet in the middle. */
export function petal(i: number, n: number): (u: number, x: number, y: number) => V3 {
  const a = (i / n) * TAU;
  const c = Math.cos(a);
  const s = Math.sin(a);
  return (u, x, y) => {
    const R = 3.05 - 2.45 * u;
    return [c * R - s * x * 0.78, y * 0.78, s * R + c * x * 0.78];
  };
}

export const edgeColour = (w: number): Rgb => (w < 0 ? COLD : PAPER);

/** The dust of the models' nodes and the floor under them. */
export const brain = (models: readonly { weights: Weights; colour: Rgb }[]): Shape =>
  shape((put, rnd) => {
    models.forEach((m, i) => {
      for (const n of net(m.weights, petal(i, models.length)).nodes) {
        const k = n.r > 0.05 ? 70 : 26;
        for (let j = 0; j < k; j++) {
          const z = rnd() * 2 - 1;
          const a = rnd() * TAU;
          const q = Math.sqrt(1 - z * z);
          const R = n.r * (1 + rnd() * 0.35);
          put(n.p[0] + R * q * Math.cos(a), n.p[1] + R * z, n.p[2] + R * q * Math.sin(a), m.colour, 0.55, 0.013);
        }
      }
    });
    for (let r = 0; r < 26; r++)
      for (let k = 0; k < 170; k++) {
        const R = 3.6 + r * 0.1;
        const a = (k / 170) * TAU;
        put(R * Math.cos(a), -0.95, R * Math.sin(a), PAPER, 0.22 * Math.exp(-(R - 3.6) * 0.9), 0.013);
      }
  });

export const SKY = 2.6;
/** A place in the sky (right ascension and declination, in degrees) on the sphere. */
export function onSky(ra: number, dec: number, R = SKY): V3 {
  const a = (ra * Math.PI) / 180;
  const d = (dec * Math.PI) / 180;
  return [-R * Math.cos(d) * Math.sin(a), R * Math.sin(d), R * Math.cos(d) * Math.cos(a)];
}

/** Stars as [right ascension, declination, 1 when a known object was found there]. */
export const sky = (stars: readonly (readonly [number, number, number])[]): Shape =>
  shape((put) => {
    const dot = (ra: number, dec: number, c: Rgb, a: number, s: number) => {
      const q = onSky(ra, dec);
      put(q[0], q[1], q[2], c, a, s);
    };
    for (const [ra, dec, known] of stars) dot(ra, dec, known ? [1, 0.86, 0.66] : [0.72, 0.78, 0.95], known ? 0.95 : 0.62, known ? 0.034 : 0.024);
    for (let d = -60; d <= 60; d += 30) for (let k = 0; k < 360; k++) dot(k, d, PAPER, 0.13, 0.01);
    for (let r = 0; r < 360; r += 30) for (let k = -84; k <= 84; k += 1.2) dot(r, k, PAPER, 0.1, 0.01);
  });

const STAR_COLOURS: readonly (readonly [number, Rgb])[] = [
  [3500, [1, 0.5, 0.24]],
  [4800, [1, 0.64, 0.36]],
  [5700, [1, 0.78, 0.5]],
  [6500, [1, 0.9, 0.74]],
  [7600, [0.84, 0.89, 1]],
  [9600, [0.64, 0.75, 1]],
];

/** The colour of a star of this temperature (kelvin); without one, that of the Sun. */
export function starColour(kelvin: number | null | undefined): Rgb {
  if (!kelvin) return STAR_COLOURS[2]![1];
  for (let i = 1; i < STAR_COLOURS.length; i++) {
    const [low, a] = STAR_COLOURS[i - 1]!;
    const [high, b] = STAR_COLOURS[i]!;
    if (kelvin < high) {
      const q = clamp((kelvin - low) / (high - low), 0, 1);
      return [mix(a[0], b[0], q), mix(a[1], b[1], q), mix(a[2], b[2], q)];
    }
  }
  return STAR_COLOURS[STAR_COLOURS.length - 1]![1];
}

/** The colour of each group of simulations (the brand's family colours). */
export const GROUP_COLOUR: Readonly<Record<string, Rgb>> = {
  earth: rgb("#E8795C"),
  water: rgb("#5BA8E6"),
  space: rgb("#9B8CF0"),
  infrastructure: rgb("#9AA3B2"),
  energy: rgb("#E3C25A"),
  economy: rgb("#5CC49A"),
  life: rgb("#E68AB0"),
  science: rgb("#9AA3B2"),
};
export const groupColour = (g: string): Rgb => GROUP_COLOUR[g] ?? GROUP_COLOUR.science!;
