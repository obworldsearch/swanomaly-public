// The canvas engine of the home page's live chain scene (Canvas 2D, hand-written, no library).
// It draws the same composition as the server-rendered still image (lib/scene.ts): eight clusters of
// stars, one per science family, and the chain along the bottom. A new block leaves the star of its
// table as a light, travels an arc to the next slot of the chain and lands with a pulse.
// Cheap by design: about 300 small draws a frame, pre-rendered glow sprites, no per-frame allocation
// of arrays, paused when the scene is off screen or the tab is hidden, and handed back to the still
// image if the frame rate cannot be held.
import {
  FrameGovernor,
  GROUP_ORDER,
  GROUP_SHORT,
  GROUP_TOKEN,
  bezier,
  buildScene,
  chainX,
  clamp,
  controlPoint,
  easeInOutCubic,
  easeOutCubic,
  groupOfTable,
  mulberry32,
  originOf,
  type GroupKey,
  type Scene,
  type TablesByGroup,
  type Variant,
} from "./scene.ts";

export interface EngineBlock {
  height: number;
  tableId: number;
  /** A recorded block of the replay (drawn without the live halo). */
  recorded?: boolean;
  restart?: boolean;
}

export interface EngineOptions {
  hero: HTMLElement;
  stage: HTMLElement;
  canvas: HTMLCanvasElement;
  tables: TablesByGroup;
  /** Names of the tables in play, for the caption at the head of the chain. */
  names: ReadonlyMap<number, string>;
  /** The blocks to start from, newest first. */
  seed: readonly EngineBlock[];
  /** Called once if the scene cannot hold its frame rate or the user asks for less motion. */
  onStill: () => void;
}

interface Node {
  height: number;
  group: GroupKey | null;
  tableId: number;
  recorded: boolean;
}

interface Comet {
  from: [number, number];
  ctrl: [number, number];
  to: [number, number];
  t0: number;
  dur: number;
  group: GroupKey | null;
  block: EngineBlock;
}

interface Ring {
  /** Which landed block it belongs to (see landed). */
  seq: number;
  t0: number;
  group: GroupKey | null;
}

interface Palette {
  light: boolean;
  text: string;
  muted: string;
  hairline: string;
  live: string;
  signal: string;
  group: Record<GroupKey, string>;
}

const WIDE_QUERY = "(min-width: 900px)";
const TRAVEL_MS = 1900;
const MAX_NODES = 48;
const DUST = 120;

type RGB = readonly [number, number, number];

function parseColour(value: string, fallback: RGB): RGB {
  const v = value.trim();
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(v);
  if (hex) {
    let h = hex[1]!;
    if (h.length === 3) h = [...h].map((c) => c + c).join("");
    const n = Number.parseInt(h, 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  }
  const rgb = /^rgba?\(\s*(\d+)[ ,]+(\d+)[ ,]+(\d+)/i.exec(v);
  if (rgb) return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3])];
  return fallback;
}

const rgba = (c: RGB, a: number): string => `rgba(${c[0]},${c[1]},${c[2]},${a < 0 ? 0 : a > 1 ? 1 : a})`;

export class SceneEngine {
  private readonly o: EngineOptions;
  private readonly ctx: CanvasRenderingContext2D;
  private scene: Scene;
  private variant: Variant;
  private pal!: Palette;
  private rgb!: { text: RGB; muted: RGB; hairline: RGB; live: RGB; signal: RGB; group: Record<GroupKey, RGB> };
  private sprites = new Map<string, HTMLCanvasElement>();
  private dpr = 1;
  private cssW = 0;
  private cssH = 0;
  private ox = 0;
  private oy = 0;
  private k = 1;
  private nodes: Node[] = [];
  private comets: Comet[] = [];
  private rings: Ring[] = [];
  private flash = new Map<number, number>();
  private shift = 0;
  private lastLanded = -1e9;
  private landed = 0;
  private pointer: { x: number; y: number } | null = null;
  private dust: Array<{ u: number; v: number; z: number; r: number; phase: number }> = [];
  private raf = 0;
  private last = 0;
  private running = false;
  private visible = true;
  private governor = new FrameGovernor();
  private slowFrames = 0;
  private observers: Array<() => void> = [];
  private destroyed = false;

  constructor(options: EngineOptions) {
    this.o = options;
    const ctx = options.canvas.getContext("2d", { alpha: true });
    if (!ctx) throw new Error("no 2d canvas");
    this.ctx = ctx;
    this.variant = matchMedia(WIDE_QUERY).matches ? "wide" : "tall";
    this.scene = buildScene(this.variant, options.tables);
    this.nodes = options.seed
      .slice(0, MAX_NODES)
      .map((b) => ({ height: b.height, tableId: b.tableId, group: groupOfTable(b.tableId), recorded: b.recorded === true }));
    const rand = mulberry32(424242);
    for (let i = 0; i < DUST; i++) this.dust.push({ u: rand(), v: rand(), z: 0.3 + rand() * 0.7, r: 0.5 + rand() * 1.1, phase: rand() * 6.28 });
    this.readPalette();
    this.measure();
    this.bind();
  }

  // ---- Setup -------------------------------------------------------------------------------------

  private readPalette(): void {
    const cs = getComputedStyle(document.documentElement);
    const get = (name: string, fallback: string) => cs.getPropertyValue(name).trim() || fallback;
    const light = document.documentElement.dataset.theme === "paper";
    const group = {} as Record<GroupKey, string>;
    for (const g of GROUP_ORDER) group[g] = get(GROUP_TOKEN[g], "#9AA3B2");
    this.pal = {
      light,
      text: get("--theme-text", "#F6F5F1"),
      muted: get("--theme-text-secondary", "#A2A5AE"),
      hairline: get("--theme-hairline", "#2A2A33"),
      live: get("--theme-live", "#6FE3C8"),
      signal: get("--color-signal-500", "#FF4A1C"),
      group,
    };
    const g2 = {} as Record<GroupKey, RGB>;
    for (const g of GROUP_ORDER) g2[g] = parseColour(group[g], [154, 163, 178]);
    this.rgb = {
      text: parseColour(this.pal.text, [246, 245, 241]),
      muted: parseColour(this.pal.muted, [162, 165, 174]),
      hairline: parseColour(this.pal.hairline, [42, 42, 51]),
      live: parseColour(this.pal.live, [111, 227, 200]),
      signal: parseColour(this.pal.signal, [255, 74, 28]),
      group: g2,
    };
    this.sprites.clear();
  }

  /** A pre-rendered soft glow of a colour, drawn many times per frame at no gradient cost. */
  private sprite(key: string, c: RGB): HTMLCanvasElement {
    const hit = this.sprites.get(key);
    if (hit) return hit;
    const size = 64;
    const el = document.createElement("canvas");
    el.width = size;
    el.height = size;
    const g = el.getContext("2d")!;
    const grad = g.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
    const core = this.pal.light ? 0.9 : 1;
    grad.addColorStop(0, rgba(this.pal.light ? c : [255, 255, 255], core));
    grad.addColorStop(0.16, rgba(c, 0.85));
    grad.addColorStop(0.45, rgba(c, 0.22));
    grad.addColorStop(1, rgba(c, 0));
    g.fillStyle = grad;
    g.fillRect(0, 0, size, size);
    this.sprites.set(key, el);
    return el;
  }

  private measure(): void {
    const hero = this.o.hero.getBoundingClientRect();
    const stage = this.o.stage.getBoundingClientRect();
    this.cssW = Math.max(1, Math.round(hero.width));
    this.cssH = Math.max(1, Math.round(hero.height));
    this.dpr = Math.min(this.slowFrames > 0 ? 1.25 : 2, window.devicePixelRatio || 1);
    const c = this.o.canvas;
    const w = Math.round(this.cssW * this.dpr);
    const h = Math.round(this.cssH * this.dpr);
    if (c.width !== w || c.height !== h) {
      c.width = w;
      c.height = h;
    }
    const variant: Variant = matchMedia(WIDE_QUERY).matches ? "wide" : "tall";
    if (variant !== this.variant) {
      this.variant = variant;
      this.scene = buildScene(variant, this.o.tables);
    }
    this.ox = stage.left - hero.left;
    this.oy = stage.top - hero.top;
    this.k = stage.width / this.scene.w;
  }

  private bind(): void {
    const on = (el: HTMLElement | Document, type: string, fn: (e: Event) => void) => {
      el.addEventListener(type, fn);
      this.observers.push(() => el.removeEventListener(type, fn));
    };
    const resize = new ResizeObserver(() => {
      this.measure();
      if (!this.running) this.draw(performance.now());
    });
    resize.observe(this.o.hero);
    resize.observe(this.o.stage);
    this.observers.push(() => resize.disconnect());

    const io = new IntersectionObserver((entries) => {
      this.visible = entries.some((e) => e.isIntersecting);
      if (this.visible) this.start();
      else this.halt();
    });
    io.observe(this.o.hero);
    this.observers.push(() => io.disconnect());

    on(document, "visibilitychange", () => (document.visibilityState === "visible" ? this.start() : this.halt()));
    on(this.o.hero, "pointermove", (e) => {
      const p = e as PointerEvent;
      if (p.pointerType === "touch") return;
      const r = this.o.hero.getBoundingClientRect();
      this.pointer = { x: p.clientX - r.left, y: p.clientY - r.top };
    });
    on(this.o.hero, "pointerleave", () => {
      this.pointer = null;
    });

    const theme = new MutationObserver(() => this.readPalette());
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    this.observers.push(() => theme.disconnect());

    const reduce = matchMedia("(prefers-reduced-motion: reduce)");
    const onReduce = () => {
      if (reduce.matches) this.giveUp();
    };
    reduce.addEventListener("change", onReduce);
    this.observers.push(() => reduce.removeEventListener("change", onReduce));
  }

  // ---- Lifecycle ----------------------------------------------------------------------------------

  start(): void {
    if (this.destroyed || this.running || !this.visible || document.visibilityState !== "visible") return;
    this.running = true;
    this.last = performance.now();
    this.raf = requestAnimationFrame(this.frame);
  }

  private halt(): void {
    this.running = false;
    cancelAnimationFrame(this.raf);
  }

  private giveUp(): void {
    this.halt();
    this.o.onStill();
  }

  destroy(): void {
    this.destroyed = true;
    this.halt();
    for (const off of this.observers) off();
    this.observers = [];
    this.ctx.clearRect(0, 0, this.o.canvas.width, this.o.canvas.height);
  }

  private frame = (now: number): void => {
    if (!this.running) return;
    const raw = now - this.last;
    const dt = Math.min(64, raw);
    this.last = now;
    if (this.governor.push(raw)) {
      // First try a lighter canvas; if it still cannot keep up, hand over to the still image.
      if (this.slowFrames === 0) {
        this.slowFrames = 1;
        this.governor = new FrameGovernor();
        this.measure();
      } else {
        this.giveUp();
        return;
      }
    }
    this.update(dt, now);
    this.draw(now);
    this.raf = requestAnimationFrame(this.frame);
  };

  // ---- Blocks -------------------------------------------------------------------------------------

  /** A block of the chain (or of the replay) arrives: a light leaves its table for the chain. */
  push(block: EngineBlock): void {
    if (this.destroyed) return;
    if (block.restart) {
      this.nodes = [];
      this.comets = [];
      this.rings = [];
      this.shift = 0;
      this.landed = 0;
    }
    const head = this.nodes[0];
    if (head && block.height <= head.height) return;
    const origin = originOf(this.scene, block.tableId);
    const chain = this.scene.chain;
    const to: [number, number] = [chainX(chain, 0, 1), chain.y];
    const now = performance.now();
    if (!origin || !this.running) {
      this.land(block, now);
      return;
    }
    const from: [number, number] = [origin.x, origin.y];
    this.flash.set(block.tableId, now);
    this.comets.push({ from, ctrl: controlPoint(from, to), to, t0: now, dur: TRAVEL_MS, group: origin.group, block });
  }

  private land(block: EngineBlock, now: number): void {
    const node: Node = { height: block.height, tableId: block.tableId, group: groupOfTable(block.tableId), recorded: block.recorded === true };
    this.nodes.unshift(node);
    if (this.nodes.length > MAX_NODES) this.nodes.length = MAX_NODES;
    this.shift += 1;
    this.lastLanded = now;
    this.landed += 1;
    this.rings.push({ seq: this.landed, t0: now, group: node.group });
  }

  // ---- Update and draw ----------------------------------------------------------------------------

  private update(dt: number, now: number): void {
    this.shift *= Math.exp(-dt / 170);
    if (this.shift < 0.001) this.shift = 0;
    for (let i = this.comets.length - 1; i >= 0; i--) {
      const c = this.comets[i]!;
      if (now - c.t0 >= c.dur) {
        this.comets.splice(i, 1);
        this.land(c.block, now);
      }
    }
    for (let i = this.rings.length - 1; i >= 0; i--) if (now - this.rings[i]!.t0 > 1500) this.rings.splice(i, 1);
  }

  private colour(g: GroupKey | null): RGB {
    return g ? this.rgb.group[g] : this.rgb.muted;
  }

  private draw(now: number): void {
    const { ctx, dpr, k, ox, oy, rgb, pal } = this;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, this.cssW, this.cssH);
    ctx.globalCompositeOperation = "source-over";
    const light = pal.light;
    const glow: GlobalCompositeOperation = light ? "source-over" : "lighter";
    const px = (x: number) => ox + x * k;
    const py = (y: number) => oy + y * k;
    const t = now / 1000;
    const ptr = this.pointer;
    const near = (x: number, y: number): number => {
      if (!ptr) return 0;
      const d = Math.hypot(x - ptr.x, y - ptr.y);
      return d > 190 ? 0 : (1 - d / 190) ** 2;
    };

    // Dust across the whole hero, drifting a little against the pointer.
    const pdx = ptr ? (ptr.x / this.cssW - 0.5) * -14 : 0;
    const pdy = ptr ? (ptr.y / this.cssH - 0.5) * -14 : 0;
    ctx.fillStyle = rgba(rgb.text, 1);
    for (const d of this.dust) {
      const a = (light ? 0.1 : 0.16) + (0.5 + 0.5 * Math.sin(t * 0.7 + d.phase)) * (light ? 0.14 : 0.3) * d.z;
      ctx.globalAlpha = a;
      ctx.beginPath();
      ctx.arc(d.u * this.cssW + pdx * d.z, d.v * this.cssH + pdy * d.z, d.r, 0, 6.2832);
      ctx.fill();
    }
    ctx.globalAlpha = 1;

    // The constellation lines of the tall stage: faint dashes from cluster to cluster.
    if (this.scene.links.length) {
      ctx.save();
      ctx.setLineDash([2, 7]);
      ctx.lineCap = "round";
      ctx.lineWidth = 1;
      ctx.strokeStyle = rgba(rgb.text, light ? 0.2 : 0.16);
      ctx.beginPath();
      for (const l of this.scene.links) {
        ctx.moveTo(px(l.x1), py(l.y1));
        ctx.lineTo(px(l.x2), py(l.y2));
      }
      ctx.stroke();
      ctx.restore();
    }

    // Clusters.
    ctx.lineWidth = 0.7;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    for (const cl of this.scene.clusters) {
      const col = rgb.group[cl.group];
      const live = cl.active ? 1 : 0.38;
      const sway = Math.sin(t * 0.25 + cl.cx) * 2.2 * k;
      const swayY = Math.cos(t * 0.21 + cl.cy) * 1.8 * k;
      ctx.strokeStyle = rgba(col, (light ? 0.34 : 0.2) * live);
      ctx.beginPath();
      for (const [a, b] of cl.edges) {
        const s1 = cl.stars[a]!;
        const s2 = cl.stars[b]!;
        ctx.moveTo(px(s1.x) + sway, py(s1.y) + swayY);
        ctx.lineTo(px(s2.x) + sway, py(s2.y) + swayY);
      }
      ctx.stroke();
      for (const s of cl.stars) {
        const x = px(s.x) + sway;
        const y = py(s.y) + swayY;
        const tw = 0.72 + 0.28 * Math.sin(t * s.speed + s.phase);
        const hot = near(x, y);
        if (s.table) {
          const f = this.flash.get(s.table.id);
          const boost = f !== undefined ? Math.max(0, 1 - (now - f) / 900) : 0;
          const size = (s.r * 7 + boost * 22) * k + hot * 12;
          ctx.globalCompositeOperation = glow;
          ctx.globalAlpha = Math.min(1, (0.55 + 0.25 * tw + boost + hot * 0.5) * live);
          ctx.drawImage(this.sprite(`g:${cl.group}`, col), x - size, y - size, size * 2, size * 2);
          ctx.globalCompositeOperation = "source-over";
          ctx.globalAlpha = 1;
          ctx.fillStyle = rgba(light ? col : rgb.text, 0.95 * live);
          ctx.beginPath();
          ctx.arc(x, y, Math.max(1.8, s.r * k * 0.5), 0, 6.2832);
          ctx.fill();
        } else {
          const r = Math.max(0.7, s.r * k * (0.8 + hot * 0.9));
          ctx.fillStyle = rgba(col, Math.min(1, (0.5 + 0.35 * tw + hot * 0.5) * live));
          ctx.beginPath();
          ctx.arc(x, y, r, 0, 6.2832);
          ctx.fill();
        }
      }
      // Label: the family's name next to its cluster, always written, never colour alone.
      ctx.font = '600 11px "Inter Variable", Inter, system-ui, sans-serif';
      (ctx as CanvasRenderingContext2D & { letterSpacing: string }).letterSpacing = "1.6px";
      ctx.fillStyle = cl.active ? rgba(col, 1) : rgba(rgb.muted, 0.95);
      const ly = py(cl.cy + cl.radius) + 22 + swayY;
      ctx.fillText(cl.active ? GROUP_SHORT[cl.group].toUpperCase() : `${GROUP_SHORT[cl.group].toUpperCase()} · PREPARED`, px(cl.cx) + sway, ly);
    }

    this.drawChain(now, px, py, glow);

    // Travelling lights.
    for (const c of this.comets) {
      const p = clamp((now - c.t0) / c.dur, 0, 1);
      const col = this.colour(c.group);
      ctx.globalCompositeOperation = glow;
      const sp = this.sprite(`g:${c.group ?? "none"}`, col);
      for (let i = 20; i >= 0; i--) {
        const q = easeInOutCubic(clamp(p - i * 0.011, 0, 1));
        const [x, y] = bezier(c.from, c.ctrl, c.to, q);
        const s = (1 - i / 21) * (i === 0 ? 20 : 15) * (k > 0.6 ? 1 : 0.8);
        ctx.globalAlpha = (1 - i / 21) * 0.9;
        ctx.drawImage(sp, px(x) - s, py(y) - s, s * 2, s * 2);
      }
      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = "source-over";
    }

    // Pulses where lights land.
    for (const r of this.rings) {
      const p = clamp((now - r.t0) / 1400, 0, 1);
      const col = this.colour(r.group);
      for (let n = 0; n < 2; n++) {
        const q = clamp(p - n * 0.16, 0, 1);
        if (q <= 0) continue;
        ctx.strokeStyle = rgba(light ? col : rgb.live, (1 - q) * 0.85);
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(px(chainX(this.scene.chain, this.landed - r.seq, this.shift)), py(this.scene.chain.y), 8 + easeOutCubic(q) * 56 * Math.max(0.7, k), 0, 6.2832);
        ctx.stroke();
      }
    }
    ctx.lineWidth = 1;
  }

  private drawChain(now: number, px: (x: number) => number, py: (y: number) => number, glow: GlobalCompositeOperation): void {
    const { ctx, scene, rgb, pal } = this;
    const chain = scene.chain;
    const y = py(chain.y);
    const light = pal.light;
    const shift = this.shift;
    const gap = chain.gap * this.k;
    const head = this.nodes[0];

    // The baseline: from the left edge to beyond the next slot, fading out toward the left.
    const x0 = 0;
    const xGhost = px(chainX(chain, -1, shift));
    const grad = ctx.createLinearGradient(x0, 0, xGhost, 0);
    grad.addColorStop(0, rgba(rgb.muted, 0));
    grad.addColorStop(0.55, rgba(rgb.muted, light ? 0.3 : 0.22));
    grad.addColorStop(1, rgba(rgb.muted, light ? 0.55 : 0.5));
    ctx.strokeStyle = grad;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(x0, y);
    ctx.lineTo(xGhost - 12, y);
    ctx.stroke();

    // Blocks, newest first. They exist only as far back as the chain the page holds.
    const size = Math.max(7, gap * 0.17);
    for (let i = this.nodes.length - 1; i >= 0; i--) {
      const n = this.nodes[i]!;
      const x = px(chainX(chain, i, shift));
      if (x < -gap) continue;
      const fade = clamp(1 - i * 0.034, 0.18, 1) * clamp(x / (this.cssW * 0.32), 0.12, 1);
      const col = this.colour(n.group);
      const isHead = i === 0;
      const s = isHead ? size * 1.5 : size;
      if (isHead && this.nodes.length > 0) {
        const since = (now - this.lastLanded) / 1000;
        ctx.globalCompositeOperation = glow;
        const halo = 30 + (n.recorded ? 0 : 4 * Math.sin(now / 420));
        ctx.globalAlpha = (light ? 0.5 : 0.75) * clamp(1.2 - since * 0.08, 0.55, 1);
        ctx.drawImage(this.sprite(`g:${n.group ?? "none"}`, col), x - halo, y - halo, halo * 2, halo * 2);
        ctx.globalAlpha = 1;
        ctx.globalCompositeOperation = "source-over";
      }
      ctx.fillStyle = rgba(light ? col : rgb.text, fade);
      ctx.strokeStyle = rgba(col, fade);
      ctx.lineWidth = isHead ? 2 : 1.4;
      ctx.beginPath();
      ctx.roundRect(x - s / 2, y - s / 2, s, s, 2);
      ctx.fill();
      ctx.stroke();
      if (!n.recorded && isHead) {
        ctx.strokeStyle = rgba(rgb.live, 0.9);
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.roundRect(x - s / 2 - 4, y - s / 2 - 4, s + 8, s + 8, 4);
        ctx.stroke();
      }
    }

    // The slot of the next block: a dashed ring that turns slowly, so the chain reads as unfinished.
    ctx.strokeStyle = rgba(rgb.signal, light ? 0.9 : 0.8);
    ctx.lineWidth = 1.3;
    ctx.setLineDash([3, 5]);
    ctx.lineDashOffset = -now / 90;
    ctx.beginPath();
    ctx.arc(xGhost, y, size * 1.05, 0, 6.2832);
    ctx.stroke();
    ctx.setLineDash([]);

    // Captions.
    ctx.textBaseline = "alphabetic";
    ctx.textAlign = "center";
    ctx.font = '500 11px "JetBrains Mono Variable", ui-monospace, monospace';
    (ctx as CanvasRenderingContext2D & { letterSpacing: string }).letterSpacing = "0.4px";
    ctx.fillStyle = rgba(rgb.muted, 1);
    ctx.fillText("NEXT BLOCK", xGhost, y - size * 2.2);
    if (head) {
      const x = px(chainX(chain, 0, shift));
      const name = this.o.names.get(head.tableId);
      ctx.fillStyle = rgba(rgb.text, 1);
      ctx.fillText(`${head.recorded ? "RECORDED " : ""}BLOCK ${head.height.toLocaleString("en-US")}`, x, y + size * 2.2 + 12);
      if (name) {
        ctx.fillStyle = rgba(rgb.muted, 1);
        ctx.fillText(name, x, y + size * 2.2 + 28);
      }
    }
    ctx.textBaseline = "middle";
  }
}
