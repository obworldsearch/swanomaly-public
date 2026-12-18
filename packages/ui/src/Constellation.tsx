"use client";
// The Constellation (§16.8): a WebGL2 star field of blocks. Angle by domain group, radius by time
// (newest on the rim), brightness by rarity. Slow drift (§16.7), pan and zoom, paused while the tab
// is hidden, still under reduced motion. A text alternative and a table view come with it (§16.10).
import { useEffect, useMemo, useRef, useState } from "react";

import { FAMILIES, GROUP_NAMES } from "./families.ts";

export interface Star {
  height: number;
  tableId: number;
  timestamp: number;
  rarityBits: string;
}

const GROUPS = Object.keys(GROUP_NAMES);

const VS = `#version 300 es
in vec2 a_pos; in float a_bright; in float a_size;
uniform vec2 u_scale; uniform vec2 u_offset; uniform float u_rot; uniform float u_px;
out float v_bright;
void main() {
  float c = cos(u_rot), s = sin(u_rot);
  vec2 p = vec2(c * a_pos.x - s * a_pos.y, s * a_pos.x + c * a_pos.y);
  gl_Position = vec4(p * u_scale + u_offset, 0.0, 1.0);
  gl_PointSize = a_size * u_px;
  v_bright = a_bright;
}`;
const FS = `#version 300 es
precision mediump float;
in float v_bright; uniform vec3 u_cold; uniform vec3 u_gold;
out vec4 o;
void main() {
  vec2 d = gl_PointCoord - 0.5; float r = length(d);
  float a = smoothstep(0.5, 0.0, r);
  float core = smoothstep(0.18, 0.0, r);
  vec3 col = mix(u_cold, u_gold, smoothstep(0.55, 1.0, v_bright));
  o = vec4(col * (0.55 + 0.45 * core), a * (0.25 + 0.75 * v_bright));
}`;

function hex(c: string): [number, number, number] {
  const n = Number.parseInt(c.replace("#", ""), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

function layout(stars: Star[]) {
  // Radius by time, as the order of blocks: a genesis dated long before the rest (devnet) or an
  // idle week would otherwise crush every other block onto the rim.
  const h0 = Math.min(...stars.map((s) => s.height));
  const h1 = Math.max(...stars.map((s) => s.height));
  const bits = stars.map((s) => Number.parseFloat(s.rarityBits) || 0);
  const b0 = Math.min(...bits);
  const b1 = Math.max(...bits);
  const pos = new Float32Array(stars.length * 2);
  const bright = new Float32Array(stars.length);
  const size = new Float32Array(stars.length);
  stars.forEach((s, i) => {
    const fam = FAMILIES[Math.floor(s.tableId / 1000) - 1];
    const g = Math.max(0, GROUPS.indexOf(fam?.group ?? ""));
    // A golden-ratio spread inside the group's sector keeps stars of one group apart.
    const within = ((s.height * 0.6180339887) % 1) * 0.8 + 0.1;
    const angle = ((g + within) / GROUPS.length) * Math.PI * 2;
    const r = 0.12 + 0.86 * (h1 > h0 ? (s.height - h0) / (h1 - h0) : 1);
    pos[i * 2] = Math.cos(angle) * r;
    pos[i * 2 + 1] = Math.sin(angle) * r;
    const b = b1 > b0 ? (bits[i]! - b0) / (b1 - b0) : 0.6;
    bright[i] = 0.45 + 0.55 * b;
    size[i] = 3.5 + 7 * b;
  });
  return { pos, bright, size };
}

/** The engraved astrolabe under the stars: time rings, one spoke per domain group, group names.
 * Drawn with the stars' own transform, so it drifts, pans and zooms with them. */
function astrolabe(el: HTMLCanvasElement | null, view: { zoom: number; x: number; y: number; rot: number }, aspect: number, dpr: number, w: number, h: number) {
  const ctx = el?.getContext("2d");
  if (!el || !ctx) return;
  if (el.width !== w || el.height !== h) {
    el.width = w;
    el.height = h;
  }
  const css = getComputedStyle(document.documentElement);
  const line = css.getPropertyValue("--color-signal-500").trim() || "#FF4A1C";
  const text = css.getPropertyValue("--theme-text-secondary").trim() || "#A2A5AE";
  const sx = view.zoom / Math.max(aspect, 1);
  const sy = view.zoom * Math.min(aspect, 1);
  const toPx = (x: number, y: number): [number, number] => {
    const c = Math.cos(view.rot);
    const s = Math.sin(view.rot);
    const rx = c * x - s * y;
    const ry = s * x + c * y;
    return [((rx * sx + view.x + 1) / 2) * w, ((1 - (ry * sy + view.y)) / 2) * h];
  };
  ctx.clearRect(0, 0, w, h);
  ctx.strokeStyle = line;
  ctx.lineWidth = dpr * 0.75;
  const [cx, cy] = toPx(0, 0);
  for (const r of [0.12, 0.35, 0.57, 0.79, 0.98]) {
    ctx.globalAlpha = r === 0.98 ? 0.4 : 0.18;
    ctx.beginPath();
    ctx.ellipse(cx, cy, r * sx * (w / 2), r * sy * (h / 2), 0, 0, Math.PI * 2);
    ctx.stroke();
  }
  ctx.font = `${11 * dpr}px "Space Grotesk Variable", system-ui, sans-serif`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  GROUPS.forEach((g, i) => {
    const a = (i / GROUPS.length) * Math.PI * 2;
    const [ex, ey] = toPx(Math.cos(a), Math.sin(a));
    const [ix, iy] = toPx(Math.cos(a) * 0.12, Math.sin(a) * 0.12);
    ctx.globalAlpha = 0.22;
    ctx.strokeStyle = line;
    ctx.beginPath();
    ctx.moveTo(ix, iy);
    ctx.lineTo(ex, ey);
    ctx.stroke();
    const mid = a + Math.PI / GROUPS.length;
    const [lx, ly] = toPx(Math.cos(mid) * 1.06, Math.sin(mid) * 1.06);
    ctx.globalAlpha = 0.85;
    ctx.fillStyle = text;
    ctx.fillText((GROUP_NAMES[g as keyof typeof GROUP_NAMES] ?? g).split(" ")[0]!.toUpperCase(), lx, ly);
  });
  ctx.globalAlpha = 1;
}

export function Constellation({ stars, label = "Constellation of recent blocks" }: { stars: Star[]; label?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const chart = useRef<HTMLCanvasElement>(null);
  const [webgl, setWebgl] = useState(true);
  const data = useMemo(() => (stars.length ? layout(stars) : null), [stars]);

  useEffect(() => {
    const el = canvas.current;
    if (!el || !data) return;
    const gl = el.getContext("webgl2", { antialias: true, premultipliedAlpha: false });
    if (!gl) {
      setWebgl(false);
      return;
    }
    const sh = (type: number, src: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, src);
      gl.compileShader(s);
      return s;
    };
    const prog = gl.createProgram()!;
    gl.attachShader(prog, sh(gl.VERTEX_SHADER, VS));
    gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, FS));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      setWebgl(false);
      return;
    }
    gl.useProgram(prog);
    const attr = (name: string, arr: Float32Array, n: number) => {
      const loc = gl.getAttribLocation(prog, name);
      const buf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, buf);
      gl.bufferData(gl.ARRAY_BUFFER, arr, gl.STATIC_DRAW);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, n, gl.FLOAT, false, 0, 0);
    };
    attr("a_pos", data.pos, 2);
    attr("a_bright", data.bright, 1);
    attr("a_size", data.size, 1);
    const u = (n: string) => gl.getUniformLocation(prog, n);
    const css = getComputedStyle(document.documentElement);
    gl.uniform3fv(u("u_cold"), hex(css.getPropertyValue("--theme-text").trim() || "#F6F5F1"));
    gl.uniform3fv(u("u_gold"), hex(css.getPropertyValue("--color-signal-300").trim() || "#FF7A55"));
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE);

    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const view = { zoom: 0.82, x: 0, y: 0, rot: 0 };
    let raf = 0;
    let last = performance.now();
    const draw = (t: number) => {
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const w = el.clientWidth * dpr;
      const h = el.clientHeight * dpr;
      if (el.width !== w || el.height !== h) {
        el.width = w;
        el.height = h;
      }
      gl.viewport(0, 0, w, h);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      // Drift: one turn in about 45 minutes, a slow 30-90 s sway of the field (§16.7).
      if (!reduce) view.rot += ((t - last) / 1000) * ((2 * Math.PI) / 2700);
      last = t;
      const aspect = w / h;
      gl.uniform2f(u("u_scale"), view.zoom / Math.max(aspect, 1), view.zoom * Math.min(aspect, 1));
      gl.uniform2f(u("u_offset"), view.x, view.y);
      gl.uniform1f(u("u_rot"), view.rot);
      gl.uniform1f(u("u_px"), dpr);
      gl.drawArrays(gl.POINTS, 0, data.bright.length);
      astrolabe(chart.current, view, aspect, dpr, w, h);
      if (!reduce && document.visibilityState === "visible") raf = requestAnimationFrame(draw);
    };
    raf = requestAnimationFrame(draw);
    const wake = () => {
      cancelAnimationFrame(raf);
      last = performance.now();
      raf = requestAnimationFrame(draw);
    };
    document.addEventListener("visibilitychange", wake);
    let drag: { x: number; y: number } | null = null;
    const down = (e: PointerEvent) => {
      drag = { x: e.clientX, y: e.clientY };
      el.setPointerCapture(e.pointerId);
    };
    const move = (e: PointerEvent) => {
      if (!drag) return;
      view.x += ((e.clientX - drag.x) / el.clientWidth) * 2;
      view.y -= ((e.clientY - drag.y) / el.clientHeight) * 2;
      drag = { x: e.clientX, y: e.clientY };
      wake();
    };
    const up = () => {
      drag = null;
    };
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      view.zoom = Math.min(8, Math.max(0.5, view.zoom * (e.deltaY < 0 ? 1.12 : 1 / 1.12)));
      wake();
    };
    el.addEventListener("pointerdown", down);
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      cancelAnimationFrame(raf);
      document.removeEventListener("visibilitychange", wake);
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("wheel", wheel);
    };
  }, [data]);

  const groups = useMemo(() => {
    const n = new Map<string, number>();
    for (const s of stars) {
      const g = FAMILIES[Math.floor(s.tableId / 1000) - 1]?.group;
      if (g) n.set(g, (n.get(g) ?? 0) + 1);
    }
    return [...n].sort((a, b) => b[1] - a[1]);
  }, [stars]);
  const summary = `${label}: ${stars.length} blocks${groups.length ? `, most in ${GROUP_NAMES[groups[0]![0] as keyof typeof GROUP_NAMES]}` : ""}. Angle shows the domain group, distance from the centre the time, brightness the rarity.`;

  return (
    <figure className="flex flex-col gap-8">
      {webgl ? (
        <div className="constellation">
          <canvas ref={chart} aria-hidden="true" />
          <canvas ref={canvas} className="stars" role="img" aria-label={summary} />
        </div>
      ) : null}
      <figcaption className="text-12 text-text-secondary">{summary} Drag to pan, scroll to zoom.</figcaption>
      <details open={!webgl}>
        <summary className="cursor-pointer text-14">Table view</summary>
        <div className="max-h-[280px] overflow-auto">
          <table className="ledger text-12">
            <thead>
              <tr>
                <th>Height</th>
                <th>Domain</th>
                <th>Rarity</th>
              </tr>
            </thead>
            <tbody>
              {stars.slice(0, 200).map((s) => (
                <tr key={s.height}>
                  <td>{s.height.toLocaleString("en-US")}</td>
                  <td>{FAMILIES[Math.floor(s.tableId / 1000) - 1]?.name ?? s.tableId}</td>
                  <td>{s.rarityBits} bits</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </figure>
  );
}
