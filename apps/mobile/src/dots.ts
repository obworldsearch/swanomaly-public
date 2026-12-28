// The scenes of the phone: the same shapes as the 3D scenes of the web (packages/ui/src/stage/shapes.ts), with a few hundred points
// instead of tens of thousands, turned and projected here and drawn as a handful of SVG paths. No drawing in this file, so it is tested.

export type SceneKind = "bell" | "seal" | "chain" | "storm" | "pay" | "cube";
export interface Cloud {
  /** x, y, z, light (0 to 1) and tint (0 or 1) of each point. */
  dots: Float32Array;
  /** Where the one orange mark is, at time `t` in seconds. */
  mark: (t: number) => readonly [number, number, number];
  pitch: number;
  /** Half-width of the scene, in its own units. */
  reach: number;
  /** How fast it turns, in radians per second. */
  speed: number;
  /** The side it shows first. */
  yaw: number;
}

const TAU = Math.PI * 2;
const STRIDE = 5;

type Put = (x: number, y: number, z: number, light: number, tint?: number) => void;

function cloud(fill: (put: Put) => void, rest: Omit<Cloud, "dots">): Cloud {
  const out: number[] = [];
  fill((x, y, z, light, tint = 0) => void out.push(x, y, z, light, tint));
  return { dots: Float32Array.from(out), ...rest };
}

/** The dotted edges of a cube of half-size `h`, turned by `turn` and centred on `c`. */
function cube(put: Put, c: readonly [number, number, number], h: number, turn: number, per: number, light: number, tint = 0) {
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  for (let ax = 0; ax < 3; ax++)
    for (const a of [-h, h])
      for (const b of [-h, h])
        for (let k = 0; k <= per; k++) {
          const q: [number, number, number] = [0, 0, 0];
          q[ax] = -h + (2 * h * k) / per;
          q[(ax + 1) % 3] = a;
          q[(ax + 2) % 3] = b;
          put(c[0] + q[0] * cos - q[2] * sin, c[1] + q[1], c[2] + q[0] * sin + q[2] * cos, light, tint);
        }
}

const BLOCKS = 9;
const blockAt = (i: number): [number, number, number] => {
  const a = i * 0.72;
  return [Math.cos(a) * 1.75, 1.25 - i * 0.3, Math.sin(a) * 1.75];
};

const MAKE: Record<SceneKind, () => Cloud> = {
  // The bell curve of the logo as a landscape, and the anomaly beside it.
  bell: () =>
    cloud(
      (put) => {
        for (let r = 0; r < 26; r++) {
          const R = (r / 25) ** 1.15 * 3.5;
          const n = 8 + r * 2;
          const y = 2.3 * Math.exp((-R * R) / (2 * 0.56 * 0.56)) - 1.05;
          for (let k = 0; k < n; k++) {
            const a = (k / n) * TAU + r * 0.37;
            put(R * Math.cos(a), y, R * Math.sin(a), 0.36 + 0.64 * Math.exp((-R * R) / 1.3) - 0.05 * R);
          }
        }
      },
      { mark: (t) => [2.2, 0.95 + 0.07 * Math.sin(t * 1.4), 0], pitch: 0.42, reach: 3, speed: 0.22, yaw: 0.5 },
    ),
  // Two keys, one seal: two linked rings.
  seal: () =>
    cloud(
      (put) => {
        for (const ring of [0, 1])
          for (let l = 0; l < 7; l++)
            for (let k = 0; k < 44; k++) {
              const a = (k / 44) * TAU;
              const b = (l / 7) * TAU + a * 2;
              const R = 1.25 + 0.28 * Math.cos(b);
              const s = 0.28 * Math.sin(b);
              const light = 0.3 + 0.6 * (0.5 + 0.5 * Math.cos(b - 0.8));
              if (ring) put(R * Math.cos(a) + 0.62, s, R * Math.sin(a), light, 1);
              else put(R * Math.cos(a) - 0.62, R * Math.sin(a), s, light);
            }
      },
      { mark: () => [0, 0, 0], pitch: 0.3, reach: 2.7, speed: 0.32, yaw: -0.5 },
    ),
  // The last blocks as a turning stair, the newest one marked.
  chain: () =>
    cloud(
      (put) => {
        for (let i = 0; i < BLOCKS; i++) cube(put, blockAt(i), 0.36, i * 0.72, 4, 0.95 - i * 0.07);
        for (let i = 0; i < 8 * (BLOCKS - 1); i++) {
          const p = blockAt(i / 8);
          put(p[0], p[1], p[2], 0.35);
        }
      },
      { mark: () => blockAt(0), pitch: 0.36, reach: 2.9, speed: 0.26, yaw: -1.9 },
    ),
  // The arms of a cyclone: one of the simulations a rig runs.
  storm: () =>
    cloud(
      (put) => {
        for (let arm = 0; arm < 5; arm++)
          for (let k = 0; k < 96; k++) {
            const u = k / 95;
            const R = 0.42 + u * 2.7;
            const a = (arm / 5) * TAU + Math.log(R / 0.42) * 2.1 + ((k * 7) % 5) * 0.045;
            put(R * Math.cos(a), 0.5 * Math.exp(-R * 0.9) + (((k * 13) % 7) - 3) * 0.03, R * Math.sin(a), 0.95 - u * 0.62);
          }
        for (let k = 0; k < 48; k++) put(0.36 * Math.cos((k / 48) * TAU), 0.42 - ((k % 4) * 0.62) / 3, 0.36 * Math.sin((k / 48) * TAU), 0.9);
      },
      { mark: () => [0, 0.55, 0], pitch: 0.78, reach: 3.3, speed: -0.5, yaw: 0 },
    ),
  // Two wallets and a payment on its way from one to the other.
  pay: () =>
    cloud(
      (put) => {
        for (const side of [-1, 1])
          for (let k = 0; k < 150; k++) {
            const y = 1 - (2 * (k + 0.5)) / 150;
            const r = Math.sqrt(1 - y * y);
            const a = k * 2.39996;
            put(side * 1.95 + 0.72 * r * Math.cos(a), 0.72 * y - 0.25, 0.72 * r * Math.sin(a), 0.75, side === 1 ? 1 : 0);
          }
        for (let k = 0; k <= 60; k++) {
          const p = path(k / 60);
          for (const dz of [-0.09, 0, 0.09]) put(p[0], p[1], p[2] + dz, dz ? 0.35 : 0.8);
        }
      },
      { mark: (t) => path((t * 0.22) % 1), pitch: 0.24, reach: 3.7, speed: 0.12, yaw: -0.35 },
    ),
  // A block inside a block: what is kept, and what keeps it.
  cube: () =>
    cloud(
      (put) => {
        cube(put, [0, 0, 0], 1.25, 0, 16, 0.8);
        cube(put, [0, 0, 0], 0.62, 0.6, 9, 0.6, 1);
      },
      { mark: () => [0, 0, 0], pitch: 0.42, reach: 2.9, speed: 0.3, yaw: -0.5 },
    ),
};

function path(u: number): [number, number, number] {
  return [-1.95 + 3.9 * u, -0.25 + 1.25 * Math.sin(u * Math.PI), 0];
}

const made = new Map<SceneKind, Cloud>();
export function cloudOf(kind: SceneKind): Cloud {
  let c = made.get(kind);
  if (!c) made.set(kind, (c = MAKE[kind]()));
  return c;
}

/** The four brightness steps, for each of the two tints: far and faint first, so the near points are drawn over them. */
export const LEVELS = 4;
export interface Drawn {
  /** `LEVELS` paths of the first tint, then as many of the second. */
  paths: string[];
  mark: { x: number; y: number; r: number };
}
export interface Frame {
  width: number;
  height: number;
  /** Centre of the scene, as a share of the frame. */
  cx?: number;
  cy?: number;
  yaw: number;
  t: number;
  zoom?: number;
}

const EYE = 9;
const round = (n: number) => Math.round(n * 10) / 10;

export function draw(c: Cloud, f: Frame): Drawn {
  const cosY = Math.cos(f.yaw);
  const sinY = Math.sin(f.yaw);
  const cosP = Math.cos(c.pitch);
  const sinP = Math.sin(c.pitch);
  const ox = f.width * (f.cx ?? 0.5);
  const oy = f.height * (f.cy ?? 0.5);
  const unit = ((Math.min(f.width * 0.56, f.height * 0.95) * (f.zoom ?? 1)) / c.reach) * EYE;
  const see = (x: number, y: number, z: number): [number, number, number] => {
    const X = x * cosY - z * sinY;
    const Z = x * sinY + z * cosY;
    const depth = Z * cosP - y * sinP;
    const s = unit / (EYE + depth);
    return [ox + X * s, oy - (y * cosP + Z * sinP) * s, depth];
  };
  const paths: string[] = Array.from({ length: LEVELS * 2 }, () => "");
  for (let i = 0; i < c.dots.length; i += STRIDE) {
    const [x, y, depth] = see(c.dots[i]!, c.dots[i + 1]!, c.dots[i + 2]!);
    if (x < -2 || y < -2 || x > f.width + 2 || y > f.height + 2) continue;
    const light = c.dots[i + 3]! * (1 - (depth / c.reach) * 0.42);
    const level = Math.max(0, Math.min(LEVELS - 1, Math.floor(light * LEVELS)));
    paths[c.dots[i + 4]! * LEVELS + level] += `M${round(x)} ${round(y)}h.1`;
  }
  const [mx, my, md] = see(...c.mark(f.t));
  return { paths, mark: { x: round(mx), y: round(my), r: round((unit / (EYE + md)) * 0.095) } };
}
