// The stage engine: one WebGL 2 canvas fixed behind the page, and any element of the page can own a view of it. A view is a camera, a
// draw function and, when wanted, things to point at. Written by hand (no 3D library), it draws only what is on screen, stops
// when nothing is, lowers its own resolution on a slow machine and never moves under "reduce motion". Without WebGL 2 there is
// no engine: the pages keep their text and their tables, which hold everything the pictures show.
import { clamp, INK, lookAt, mix, mul, PAPER, perspective, project, random, type M4, type Rgb, segmentDistance, shift, SIGNAL, TAU, type V3 } from "./math.ts";
import { BALL_FS, BALL_VS, CUBE_FS, CUBE_VS, MORPH_FS, MORPH_VS, RIB_FS, RIB_VS, SIM_FS, SIM_VS, STAR_FS, STAR_VS } from "./shaders.ts";

/** Particles of a cloud. Every shape has this many, so any shape can become any other. */
export const PARTICLES = 26_000;
const SIM_PARTICLES = 16_000;

export interface Shape {
  p: Float32Array;
  c: Float32Array;
  s: Float32Array;
  /** Height of the slow wave that crosses the shape. */
  wave: number;
}

/** What the pointer reads on a thing: plain text only, never markup. */
export interface Tip {
  title: string;
  mono?: boolean;
  lines?: readonly string[];
}

export interface Item {
  p: V3;
  r?: number;
  /** Smallest pointing distance, in pixels. */
  hit?: number;
  /** The two ends of a long thing: the whole segment can be pointed at, not only its middle. */
  e?: readonly [V3, V3];
  tip?: Tip | (() => Tip);
}

export interface Label {
  p: V3;
  el: HTMLElement;
  /** Half its width in pixels, measured once. */
  half?: number;
}

/** The kinds of table simulation the engine can illustrate. */
export type SimKind = 0 | 1 | 2 | 3 | 4 | 5 | 6;

interface Program {
  p: WebGLProgram;
  u: Record<string, WebGLUniformLocation | null>;
}

export interface CubeSpec {
  p: V3;
  s: V3;
  /** Turn around the vertical axis. */
  r?: number;
  c: Rgb;
  a?: number;
}
export interface RibbonSpec {
  a: V3;
  b: V3;
  c: Rgb;
  o: number;
  w: number;
  /** Phase of the light that runs along it; negative for none. */
  flow: number;
}
export interface BallSpec {
  p: V3;
  r: number;
  c: Rgb;
  /** 1: solid. 2: glow. */
  a?: number;
}

export interface Cubes {
  vao: WebGLVertexArrayObject;
  n: number;
  /** Changes how strong each cube is (1: full, 0: gone into the dark). */
  fade: (alpha: (i: number) => number) => void;
}
export interface Ribbons {
  vao: WebGLVertexArrayObject;
  n: number;
}
export interface Balls {
  vao: WebGLVertexArrayObject;
  n: number;
  set: (i: number, b: BallSpec) => void;
  push: () => void;
}

export interface CameraGoal {
  yaw: number;
  pitch: number;
  dist: number;
  /** Where the subject sits in the frame, in halves of the frame. */
  ox: number;
  oy: number;
  target: V3;
}

export interface ViewOptions extends Partial<CameraGoal> {
  draw: (v: View, dt: number) => void;
  /** Turns by itself, in radians per second. */
  spin?: number;
  grab?: boolean;
  items?: readonly Item[] | null;
  pick?: (i: number) => void;
  labels?: readonly Label[];
  minDist?: number;
  maxDist?: number;
  minPitch?: number;
  maxPitch?: number;
}

const OWN = "a,button,input,select,textarea,summary,.solid";

export const reduced = (): boolean => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

export class View {
  readonly engine: Engine;
  readonly el: HTMLElement;
  yaw: number;
  pitch: number;
  dist: number;
  ox: number;
  oy: number;
  target: V3;
  goal: CameraGoal;
  spin: number;
  draw: (v: View, dt: number) => void;
  items: readonly Item[] | null;
  pick: ((i: number) => void) | null;
  labels: readonly Label[];
  hover: number | null = null;
  dragging: [number, number] | null = null;
  /** Speed left by the last drag. */
  drift = 0;
  VP: M4 = new Float32Array(16);
  eye: V3 = [0, 0, 1];
  axisX: V3 = [1, 0, 0];
  axisY: V3 = [0, 1, 0];
  /** Pixels per unit at distance 1. */
  scale = 1;
  half: [number, number] = [1, 1];
  private moved = 0;
  private readonly fov = 0.7;
  private readonly limits: { minDist: number; maxDist: number; minPitch: number; maxPitch: number };
  private readonly off: (() => void)[] = [];

  constructor(engine: Engine, el: HTMLElement, o: ViewOptions) {
    this.engine = engine;
    this.el = el;
    this.yaw = o.yaw ?? 0;
    this.pitch = o.pitch ?? 0.2;
    this.dist = o.dist ?? 6;
    this.ox = o.ox ?? 0;
    this.oy = o.oy ?? 0;
    this.target = o.target ?? [0, 0, 0];
    this.goal = { yaw: this.yaw, pitch: this.pitch, dist: this.dist, ox: this.ox, oy: this.oy, target: this.target };
    this.spin = o.spin ?? 0.06;
    this.draw = o.draw;
    this.items = o.items ?? null;
    this.pick = o.pick ?? null;
    this.labels = o.labels ?? [];
    this.limits = { minDist: o.minDist ?? 2, maxDist: o.maxDist ?? 24, minPitch: o.minPitch ?? -1.2, maxPitch: o.maxPitch ?? 1.2 };
    if (o.grab !== false) this.hands();
  }

  /** Where the camera should go; it gets there smoothly. */
  to(o: Partial<CameraGoal>): void {
    Object.assign(this.goal, o);
  }

  zoom(f: number): void {
    this.goal.dist = clamp(this.goal.dist * f, this.limits.minDist, this.limits.maxDist);
  }

  project(p: V3): V3 {
    return project(this.VP, p);
  }

  remove(): void {
    for (const f of this.off) f();
    this.engine.drop(this);
  }

  private listen<K extends keyof HTMLElementEventMap>(name: K, f: (e: HTMLElementEventMap[K]) => void): void {
    this.el.addEventListener(name, f);
    this.off.push(() => this.el.removeEventListener(name, f));
  }

  private hands(): void {
    // Vertical swipes stay with the page: a finger that scrolls never turns the scene.
    this.el.style.touchAction = "pan-y";
    this.listen("pointerdown", (e) => {
      if (e.button !== 0 || (e.target as Element).closest(OWN)) return;
      this.dragging = [e.clientX, e.clientY];
      this.moved = 0;
      this.el.setPointerCapture(e.pointerId);
    });
    this.listen("pointermove", (e) => {
      if (!this.dragging) return;
      const dx = e.clientX - this.dragging[0];
      const dy = e.clientY - this.dragging[1];
      this.moved += Math.abs(dx) + Math.abs(dy);
      this.drift = dx * 0.0045;
      this.goal.yaw += this.drift;
      this.yaw += this.drift;
      if (e.pointerType === "mouse") {
        this.goal.pitch = clamp(this.goal.pitch + dy * 0.004, this.limits.minPitch, this.limits.maxPitch);
        this.pitch = clamp(this.pitch + dy * 0.004, this.limits.minPitch, this.limits.maxPitch);
      }
      this.dragging = [e.clientX, e.clientY];
    });
    this.listen("pointerup", () => {
      if (this.dragging && this.moved < 6 && this.hover !== null && this.pick) this.pick(this.hover);
      this.dragging = null;
    });
    this.listen("pointercancel", () => {
      this.dragging = null;
    });
  }

  /** Moves the camera, sets the frame and draws. Returns false when the element is off screen. */
  frame(dt: number): boolean {
    const E = this.engine;
    const b = this.el.getBoundingClientRect();
    const H = innerHeight;
    if (b.bottom < 0 || b.top > H || b.width < 2 || b.height < 2) return false;
    const { still } = E;
    const k = still ? 1 : 1 - Math.exp(-dt * 3.2);
    const g = this.goal;
    if (!this.dragging) {
      g.yaw += (still ? 0 : this.spin * dt) + this.drift;
      this.drift *= 0.94;
    }
    this.yaw += (g.yaw - this.yaw) * (this.dragging ? 1 : Math.min(1, k * 1.6));
    this.pitch += (g.pitch - this.pitch) * k;
    this.dist += (g.dist - this.dist) * k;
    this.ox += (g.ox - this.ox) * k;
    this.oy += (g.oy - this.oy) * k;
    const t = this.target;
    this.target = [t[0] + (g.target[0] - t[0]) * k, t[1] + (g.target[1] - t[1]) * k, t[2] + (g.target[2] - t[2]) * k];

    const w = b.width;
    const h = b.height;
    const d = E.canvas.width / innerWidth;
    // A subject set aside needs room: the camera steps back when the frame is not wide enough for it.
    const D = this.dist * (this.ox && w > h ? clamp(1.62 / (w / h), 1, 1.4) : 1);
    const cp = Math.cos(this.pitch);
    this.eye = [this.target[0] + D * cp * Math.sin(this.yaw), this.target[1] + D * Math.sin(this.pitch), this.target[2] + D * cp * Math.cos(this.yaw)];
    const V = lookAt(this.eye, this.target);
    this.axisX = [V[0]!, V[4]!, V[8]!];
    this.axisY = [V[1]!, V[5]!, V[9]!];
    const fov = w < h ? 2 * Math.atan(Math.tan(this.fov / 2) * Math.min(1.75, (h / w) * 0.92)) : this.fov;
    this.VP = mul(shift(this.ox * clamp((w / h - 0.3) / 1.2, 0, 1), this.oy), mul(perspective(fov, w / h, 0.1, 60), V));
    this.scale = (h * d) / Math.tan(fov / 2) / 2;
    this.half = [(w * d) / 2, (h * d) / 2];

    const { gl } = E;
    const X = Math.round(b.left * d);
    const Y = Math.round((H - b.bottom) * d);
    const y0 = Math.max(0, Y);
    gl.viewport(X, Y, Math.round(w * d), Math.round(h * d));
    gl.scissor(Math.max(0, X), y0, Math.round(w * d), Math.max(0, Math.min(E.canvas.height, Math.round((H - b.top) * d)) - y0));

    if (this.items) this.point(b, d);
    for (const l of this.labels) {
      const q = this.project(l.p);
      // Kept whole inside the view: half its width from either edge.
      const half = (l.half ??= l.el.offsetWidth / 2 + 8);
      const x = Math.min(Math.max(q[0] * w, half), Math.max(half, w - half));
      l.el.style.transform = `translate(${x.toFixed(1)}px,${(q[1] * h).toFixed(1)}px)`;
      l.el.style.opacity = q[2] > 0 ? "1" : "0";
    }
    this.draw(this, dt);
    return true;
  }

  private point(b: DOMRect, d: number): void {
    const items = this.items ?? [];
    const P = this.engine.pointer;
    const w = b.width;
    const h = b.height;
    const mx = P.x - b.left;
    const my = P.y - b.top;
    let best: number | null = null;
    let near = Infinity;
    if (P.free && !this.dragging && mx > 0 && mx < w && my > 0 && my < h) {
      for (let i = 0; i < items.length; i++) {
        const it = items[i]!;
        const q = this.project(it.p);
        if (q[2] <= 0 || q[2] >= near) continue;
        let far = Math.hypot(q[0] * w - mx, q[1] * h - my);
        if (it.e) {
          const s = this.project(it.e[0]);
          const e = this.project(it.e[1]);
          far = segmentDistance(mx, my, s[0] * w, s[1] * h, e[0] * w, e[1] * h);
        }
        if (far < Math.max(it.hit ?? 9, ((it.r ?? 0) * this.scale) / d / q[2])) {
          near = q[2];
          best = i;
        }
      }
    }
    if (best !== this.hover) {
      this.hover = best;
      this.el.style.cursor = best === null ? "" : "pointer";
    }
    const t = best === null ? undefined : items[best]?.tip;
    this.engine.tip(this, t === undefined ? null : typeof t === "function" ? t() : t);
  }
}

/** The same particles take one shape after another. */
export class Cloud {
  readonly vao: WebGLVertexArrayObject;
  /** How far the change of shape is, 0 to 1. */
  t: number;
  wave: number;
  waveNow: number;
  private readonly a = new Float32Array(PARTICLES * 3);
  private readonly b = new Float32Array(PARTICLES * 3);
  private readonly ca = new Float32Array(PARTICLES * 4);
  private readonly cb = new Float32Array(PARTICLES * 4);
  private readonly s = new Float32Array(PARTICLES * 3);
  private readonly buffers: WebGLBuffer[];
  private readonly gl: WebGL2RenderingContext;
  private readonly still: boolean;

  constructor(E: Engine, shape: Shape) {
    this.gl = E.gl;
    this.still = E.still;
    const rnd = random(11);
    this.b.set(shape.p);
    this.cb.set(shape.c);
    for (let i = 0; i < PARTICLES; i++) {
      const an = rnd() * TAU;
      const z = rnd() * 2 - 1;
      const R = 5 + rnd() * 5;
      const q = Math.sqrt(1 - z * z);
      this.a.set([R * q * Math.cos(an), R * z, R * q * Math.sin(an)], i * 3);
      this.ca.set([1, 1, 1, 0], i * 4);
      this.s.set([0.01, shape.s[i]!, rnd()], i * 3);
    }
    this.t = this.still ? 1 : 0;
    this.wave = this.waveNow = shape.wave;
    const pr = E.program("morph");
    this.vao = E.vertexArray();
    const { gl } = this;
    this.buffers = [
      E.attribute(pr, "a", this.a, 3, 0, gl.DYNAMIC_DRAW),
      E.attribute(pr, "b", this.b, 3, 0, gl.DYNAMIC_DRAW),
      E.attribute(pr, "ca", this.ca, 4, 0, gl.DYNAMIC_DRAW),
      E.attribute(pr, "cb", this.cb, 4, 0, gl.DYNAMIC_DRAW),
      E.attribute(pr, "s", this.s, 3, 0, gl.DYNAMIC_DRAW),
    ];
  }

  /** Starts the change to another shape from wherever the particles are now. */
  to(shape: Shape): void {
    const { a, b, ca, cb, s, gl } = this;
    for (let i = 0; i < PARTICLES; i++) {
      let e = clamp((this.t - s[i * 3 + 2]! * 0.45) / 0.55, 0, 1);
      e = e * e * (3 - 2 * e);
      for (let k = 0; k < 3; k++) a[i * 3 + k] = mix(a[i * 3 + k]!, b[i * 3 + k]!, e);
      for (let k = 0; k < 4; k++) ca[i * 4 + k] = mix(ca[i * 4 + k]!, cb[i * 4 + k]!, e);
      s[i * 3] = mix(s[i * 3]!, s[i * 3 + 1]!, e);
      s[i * 3 + 1] = shape.s[i]!;
    }
    b.set(shape.p);
    cb.set(shape.c);
    this.wave = shape.wave;
    this.t = this.still ? 1 : 0;
    [a, b, ca, cb, s].forEach((data, i) => {
      gl.bindBuffer(gl.ARRAY_BUFFER, this.buffers[i]!);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, data);
    });
  }
}

const QUAD = new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]);

function boxGeometry(): { v: Float32Array; n: Float32Array; u: Float32Array } {
  const v: number[] = [];
  const n: number[] = [];
  const u: number[] = [];
  const ring: [number, number][] = [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]];
  for (const ax of [0, 1, 2])
    for (const s of [1, -1])
      for (const [x, y] of s > 0 ? ring : [...ring].reverse()) {
        const p = [0, 0, 0];
        const m = [0, 0, 0];
        p[ax] = s * 0.5;
        p[(ax + 1) % 3] = x - 0.5;
        p[(ax + 2) % 3] = y - 0.5;
        m[ax] = s;
        v.push(...p);
        n.push(...m);
        u.push(x, y);
      }
  return { v: new Float32Array(v), n: new Float32Array(n), u: new Float32Array(u) };
}

const SOURCES = {
  morph: [MORPH_VS, MORPH_FS],
  cube: [CUBE_VS, CUBE_FS],
  rib: [RIB_VS, RIB_FS],
  ball: [BALL_VS, BALL_FS],
  sim: [SIM_VS, SIM_FS],
  star: [STAR_VS, STAR_FS],
} as const;
type ProgramName = keyof typeof SOURCES;

export interface StarLook {
  /** Centre in the frame, in halves of the frame, and radius in halves of its smaller side. */
  x: number;
  y: number;
  size: number;
  /** Radius of the passing body, in star radii, and where it is. */
  q: number;
  px: number;
  py: number;
  light: number;
  col: Rgb;
}

export class Engine {
  readonly canvas: HTMLCanvasElement;
  readonly gl: WebGL2RenderingContext;
  readonly still: boolean;
  pointer = { x: -1e4, y: -1e4, free: false };
  time = 0;
  /** Things the pages share, so that one page's particles become the next page's. */
  readonly shared = new Map<string, unknown>();
  cloud: Cloud | null = null;
  private shapeName = "";
  private readonly views = new Set<View>();
  private readonly programs = new Map<ProgramName, Program>();
  private readonly box = boxGeometry();
  private readonly tipEl: HTMLElement;
  private tipOwner: unknown = null;
  private tipKey = "";
  private raf = 0;
  private last = 0;
  private blank = true;
  private simVao: WebGLVertexArrayObject | null = null;
  private starVao: WebGLVertexArrayObject | null = null;
  /**
   * Pictures a second at most. 0 holds the scene still: it is drawn again only when something on the page moves. For an app that shares the
   * graphics card with other work, like the miner.
   */
  pace = Infinity;
  private where = "";
  private until = 0;
  /** Share of the full resolution, lowered when the frames come late. */
  private quality = 1;
  private late = 0;
  private frames = 0;
  private readonly off: (() => void)[] = [];

  /** The engine of a canvas, or null where WebGL 2 is missing. */
  static on(canvas: HTMLCanvasElement, tipEl: HTMLElement, light = false): Engine | null {
    const gl = canvas.getContext("webgl2", { antialias: !light, alpha: false, powerPreference: light ? "low-power" : "high-performance" });
    if (!gl) return null;
    try {
      return new Engine(canvas, gl, tipEl);
    } catch {
      // A driver that refuses a shader: the pages keep their text and tables.
      return null;
    }
  }

  private constructor(canvas: HTMLCanvasElement, gl: WebGL2RenderingContext, tipEl: HTMLElement) {
    this.canvas = canvas;
    this.gl = gl;
    this.tipEl = tipEl;
    this.still = reduced();
    this.program("morph");
    const seen = (e: PointerEvent) => {
      const t = e.target;
      this.pointer = { x: e.clientX, y: e.clientY, free: !(t instanceof Element && t.closest(OWN)) };
    };
    const gone = () => {
      this.pointer = { x: -1e4, y: -1e4, free: false };
    };
    const seenAgain = () => {
      this.last = 0;
    };
    addEventListener("pointermove", seen, { passive: true });
    addEventListener("pointerdown", seen, { passive: true, capture: true });
    document.addEventListener("pointerleave", gone);
    document.addEventListener("visibilitychange", seenAgain);
    this.off.push(
      () => removeEventListener("pointermove", seen),
      () => removeEventListener("pointerdown", seen, { capture: true }),
      () => document.removeEventListener("pointerleave", gone),
      () => document.removeEventListener("visibilitychange", seenAgain),
    );
  }

  start(): void {
    if (!this.raf) this.raf = requestAnimationFrame(this.tick);
  }

  stop(): void {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    for (const f of this.off) f();
  }

  view(el: HTMLElement, o: ViewOptions): View {
    const v = new View(this, el, o);
    this.views.add(v);
    this.where = "";
    return v;
  }

  drop(v: View): void {
    this.views.delete(v);
    this.tip(v, null);
  }

  /** Something built once and kept. */
  once<T>(key: string, make: () => T): T {
    if (!this.shared.has(key)) this.shared.set(key, make());
    return this.shared.get(key) as T;
  }

  /** Sends the particles to a shape; the shape is built the first time it is wanted. */
  become(name: string, make: () => Shape): Cloud {
    if (this.cloud && this.shapeName === name) return this.cloud;
    const shape = this.once(`shape:${name}`, make);
    if (this.cloud) this.cloud.to(shape);
    else this.cloud = new Cloud(this, shape);
    this.shapeName = name;
    return this.cloud;
  }

  private readonly tick = (now: number): void => {
    this.raf = requestAnimationFrame(this.tick);
    if (!this.due(now)) return;
    const ms = this.last ? now - this.last : 16;
    this.last = now;
    if (this.pace === Infinity) this.watch(ms);
    const dt = Math.min(0.05, ms / 1000);
    this.time += this.still ? 0 : dt;
    this.step(dt);
  };

  /** Whether the next picture is wanted now, at this pace. */
  private due(now: number): boolean {
    if (this.pace === Infinity) return true;
    if (this.pace > 0) return now - this.last >= 1000 / this.pace - 4;
    let where = `${innerWidth}x${innerHeight}`;
    for (const v of this.views) {
      const b = v.el.getBoundingClientRect();
      where += `|${b.left | 0},${b.top | 0},${b.width | 0}`;
    }
    if (where !== this.where) {
      this.where = where;
      this.until = now + 2_600;
    }
    return now < this.until;
  }

  /** Late frames lower the resolution, a step at a time. A frame later than 200 ms is a paused tab, not a slow machine. */
  private watch(ms: number): void {
    if (ms > 200) return;
    this.frames += 1;
    this.late += ms > 26 ? 1 : 0;
    if (this.frames < 60) return;
    if (this.late > 36 && this.quality > 0.5) this.quality = Math.max(0.5, this.quality * 0.8);
    this.frames = this.late = 0;
  }

  step(dt: number): void {
    const { gl, canvas } = this;
    const d = Math.min(devicePixelRatio || 1, innerWidth < 700 ? 2 : 1.6) * this.quality;
    const w = Math.round(innerWidth * d);
    const h = Math.round(innerHeight * d);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      this.blank = false;
    }
    if (this.views.size === 0 && this.blank) return;
    gl.disable(gl.SCISSOR_TEST);
    gl.depthMask(true);
    gl.clearColor(INK[0], INK[1], INK[2], 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.SCISSOR_TEST);
    gl.enable(gl.DEPTH_TEST);
    let drawn = 0;
    for (const v of this.views) drawn += v.frame(dt) ? 1 : 0;
    this.blank = drawn === 0;
  }

  /** The small panel that follows the pointer. Text is written as text, never as markup. */
  tip(owner: unknown, t: Tip | null): void {
    const el = this.tipEl;
    if (!t) {
      if (this.tipOwner === owner) {
        el.classList.remove("on");
        this.tipOwner = null;
      }
      return;
    }
    this.tipOwner = owner;
    const key = [t.title, ...(t.lines ?? [])].join("\n");
    if (key !== this.tipKey) {
      this.tipKey = key;
      const b = document.createElement("b");
      b.textContent = t.title;
      if (t.mono) b.className = "mono";
      el.replaceChildren(
        b,
        ...(t.lines ?? []).map((l) => {
          const s = document.createElement("span");
          s.textContent = l;
          return s;
        }),
      );
    }
    el.classList.add("on");
    const x = Math.min(this.pointer.x + 16, innerWidth - el.offsetWidth - 12);
    const y = Math.min(this.pointer.y + 16, innerHeight - el.offsetHeight - 12);
    el.style.transform = `translate(${x}px,${y}px)`;
  }

  /* ---- building ---- */
  program(name: ProgramName): Program {
    const had = this.programs.get(name);
    if (had) return had;
    const { gl } = this;
    const p = gl.createProgram();
    SOURCES[name].forEach((source, i) => {
      const s = gl.createShader(i === 0 ? gl.VERTEX_SHADER : gl.FRAGMENT_SHADER);
      if (!s) throw new Error("no shader");
      gl.shaderSource(s, `#version 300 es\nprecision highp float;\n${source}`);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(`${name}: ${gl.getShaderInfoLog(s) ?? ""}`);
      gl.attachShader(p, s);
    });
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(`${name}: ${gl.getProgramInfoLog(p) ?? ""}`);
    const u: Program["u"] = {};
    const count = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) as number;
    for (let i = 0; i < count; i++) {
      const info = gl.getActiveUniform(p, i);
      if (info) u[info.name] = gl.getUniformLocation(p, info.name);
    }
    const made = { p, u };
    this.programs.set(name, made);
    return made;
  }

  vertexArray(): WebGLVertexArrayObject {
    const vao = this.gl.createVertexArray();
    this.gl.bindVertexArray(vao);
    return vao;
  }

  attribute(pr: Program, name: string, data: Float32Array, size: number, divisor = 0, usage: number = this.gl.STATIC_DRAW): WebGLBuffer {
    const { gl } = this;
    const at = gl.getAttribLocation(pr.p, name);
    const b = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, b);
    gl.bufferData(gl.ARRAY_BUFFER, data, usage);
    if (at >= 0) {
      gl.enableVertexAttribArray(at);
      gl.vertexAttribPointer(at, size, gl.FLOAT, false, 0, 0);
      if (divisor) gl.vertexAttribDivisor(at, divisor);
    }
    return b;
  }

  cubes(list: readonly CubeSpec[]): Cubes {
    const { gl } = this;
    const n = list.length;
    const ip = new Float32Array(n * 3);
    const is = new Float32Array(n * 3);
    const ir = new Float32Array(n);
    const ic = new Float32Array(n * 4);
    list.forEach((c, i) => {
      ip.set(c.p, i * 3);
      is.set(c.s, i * 3);
      ir[i] = c.r ?? 0;
      ic.set([...c.c, c.a ?? 1], i * 4);
    });
    const pr = this.program("cube");
    const vao = this.vertexArray();
    this.attribute(pr, "p", this.box.v, 3);
    this.attribute(pr, "n", this.box.n, 3);
    this.attribute(pr, "uv", this.box.u, 2);
    this.attribute(pr, "ip", ip, 3, 1);
    this.attribute(pr, "is", is, 3, 1);
    this.attribute(pr, "ir", ir, 1, 1);
    const colours = this.attribute(pr, "ic", ic, 4, 1, gl.DYNAMIC_DRAW);
    return {
      vao,
      n,
      fade(alpha) {
        for (let i = 0; i < n; i++) ic[i * 4 + 3] = alpha(i);
        gl.bindBuffer(gl.ARRAY_BUFFER, colours);
        gl.bufferSubData(gl.ARRAY_BUFFER, 0, ic);
      },
    };
  }

  ribbons(list: readonly RibbonSpec[]): Ribbons {
    const n = list.length;
    const a = new Float32Array(n * 3);
    const b = new Float32Array(n * 3);
    const c = new Float32Array(n * 4);
    const w = new Float32Array(n * 2);
    list.forEach((s, i) => {
      a.set(s.a, i * 3);
      b.set(s.b, i * 3);
      c.set([...s.c, s.o], i * 4);
      w.set([s.w, s.flow], i * 2);
    });
    const pr = this.program("rib");
    const vao = this.vertexArray();
    this.attribute(pr, "q", new Float32Array([0, -1, 1, -1, 0, 1, 1, 1]), 2);
    this.attribute(pr, "A", a, 3, 1);
    this.attribute(pr, "B", b, 3, 1);
    this.attribute(pr, "c", c, 4, 1);
    this.attribute(pr, "w", w, 2, 1);
    return { vao, n };
  }

  balls(list: readonly BallSpec[]): Balls {
    const { gl } = this;
    const n = list.length;
    const b = new Float32Array(n * 4);
    const c = new Float32Array(n * 4);
    const set = (i: number, s: BallSpec) => {
      b.set([...s.p, s.r], i * 4);
      c.set([...s.c, s.a ?? 1], i * 4);
    };
    list.forEach((s, i) => set(i, s));
    const pr = this.program("ball");
    const vao = this.vertexArray();
    this.attribute(pr, "q", QUAD, 2);
    const at = this.attribute(pr, "b", b, 4, 1, gl.DYNAMIC_DRAW);
    const col = this.attribute(pr, "c", c, 4, 1, gl.DYNAMIC_DRAW);
    return {
      vao,
      n,
      set,
      push() {
        gl.bindBuffer(gl.ARRAY_BUFFER, at);
        gl.bufferSubData(gl.ARRAY_BUFFER, 0, b);
        gl.bindBuffer(gl.ARRAY_BUFFER, col);
        gl.bufferSubData(gl.ARRAY_BUFFER, 0, c);
      },
    };
  }

  /* ---- drawing ---- */
  private use(name: ProgramName, blend: "add" | "over" | "none", v: View): Program {
    const { gl } = this;
    if (blend === "none") {
      gl.disable(gl.BLEND);
      gl.depthMask(true);
    } else {
      gl.enable(gl.BLEND);
      if (blend === "add") gl.blendFunc(gl.SRC_ALPHA, gl.ONE);
      else gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
    }
    const pr = this.program(name);
    gl.useProgram(pr.p);
    if (pr.u.VP) gl.uniformMatrix4fv(pr.u.VP, false, v.VP);
    return pr;
  }

  drawCloud(v: View, c: Cloud, dt: number, alpha = 1): void {
    const { gl } = this;
    c.t = Math.min(1, c.t + dt / 2.1);
    c.waveNow += (c.wave - c.waveNow) * Math.min(1, dt * 1.6);
    const { u } = this.use("morph", "add", v);
    gl.uniform1f(u.t!, c.t);
    gl.uniform1f(u.T!, this.time);
    gl.uniform1f(u.PX!, v.scale);
    gl.uniform1f(u.A!, alpha);
    gl.uniform1f(u.W!, this.still ? 0 : c.waveNow);
    gl.bindVertexArray(c.vao);
    gl.drawArrays(gl.POINTS, 0, PARTICLES);
  }

  /** `grow` from 0 to 1 raises the cubes one after the other; `fog` is where they start to fade, over `depth`. */
  drawCubes(v: View, c: Cubes, grow = 1, fog = 1e4, depth = 1): void {
    const { gl } = this;
    const { u } = this.use("cube", "none", v);
    gl.enable(gl.CULL_FACE);
    gl.uniform1f(u.G!, grow >= 1 ? -1 : grow);
    gl.uniform1f(u.F!, fog);
    gl.uniform1f(u.E!, depth);
    gl.bindVertexArray(c.vao);
    gl.drawArraysInstanced(gl.TRIANGLES, 0, 36, c.n);
    gl.disable(gl.CULL_FACE);
  }

  drawRibbons(v: View, r: Ribbons, alpha = 1): void {
    const { gl } = this;
    const { u } = this.use("rib", "add", v);
    gl.uniform2f(u.R!, v.half[0], v.half[1]);
    gl.uniform1f(u.T!, this.time);
    gl.uniform1f(u.O!, alpha);
    gl.bindVertexArray(r.vao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, r.n);
  }

  drawBalls(v: View, b: Balls): void {
    const { gl } = this;
    const { u } = this.use("ball", "over", v);
    gl.uniform3f(u.X!, v.axisX[0], v.axisX[1], v.axisX[2]);
    gl.uniform3f(u.Y!, v.axisY[0], v.axisY[1], v.axisY[2]);
    gl.bindVertexArray(b.vao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, b.n);
  }

  /** The anomaly: the one orange thing of a scene. */
  drawAnomaly(v: View, p: V3, r: number): void {
    const b = this.once("anomaly", () => this.balls([{ p, r, c: SIGNAL, a: 2 }, { p, r, c: SIGNAL }]));
    b.set(0, { p, r, c: SIGNAL, a: 2 });
    b.set(1, { p, r, c: SIGNAL });
    b.push();
    this.drawBalls(v, b);
  }

  /** A pale glow on what the pointer is on. */
  drawGlow(v: View, p: V3, r: number, c: Rgb = PAPER): void {
    const b = this.once("glow", () => this.balls([{ p, r, c, a: 2 }]));
    b.set(0, { p, r, c, a: 2 });
    b.push();
    this.drawBalls(v, b);
  }

  drawSim(v: View, kind: SimKind, col: Rgb, alpha = 1, size = 1, count = SIM_PARTICLES): void {
    const { gl } = this;
    const { p, u } = this.use("sim", "add", v);
    if (!this.simVao) {
      const rnd = random(23);
      const r = new Float32Array(SIM_PARTICLES * 4);
      for (let i = 0; i < r.length; i++) r[i] = rnd();
      this.simVao = this.vertexArray();
      this.attribute({ p, u }, "r", r, 4);
    }
    gl.uniform4f(u.M!, 0, 0, 0, size);
    gl.uniform1f(u.T!, this.still ? 9 : this.time + 4);
    gl.uniform1f(u.PX!, v.scale);
    gl.uniform1f(u.A!, alpha);
    gl.uniform1i(u.K!, kind);
    gl.uniform3f(u.C!, col[0], col[1], col[2]);
    gl.bindVertexArray(this.simVao);
    gl.drawArrays(gl.POINTS, 0, Math.min(count, SIM_PARTICLES));
  }

  drawStar(v: View, o: StarLook): void {
    const { gl } = this;
    const { p, u } = this.use("star", "none", v);
    if (!this.starVao) {
      this.starVao = this.vertexArray();
      this.attribute({ p, u }, "q", QUAD, 2);
    }
    gl.uniform2f(u.R!, v.half[0], v.half[1]);
    gl.uniform2f(u.O!, o.x * v.half[0], o.y * v.half[1]);
    gl.uniform1f(u.S!, o.size * Math.min(v.half[0], v.half[1]));
    gl.uniform1f(u.T!, this.still ? 3 : this.time);
    gl.uniform1f(u.Q!, o.q);
    gl.uniform1f(u.X!, o.px);
    gl.uniform1f(u.Yb!, o.py);
    gl.uniform1f(u.L!, o.light);
    gl.uniform3f(u.C!, o.col[0], o.col[1], o.col[2]);
    gl.bindVertexArray(this.starVao);
    gl.disable(gl.DEPTH_TEST);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.enable(gl.DEPTH_TEST);
  }
}
