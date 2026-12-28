// The same scenes for a page made without React (the Discovery site): one canvas behind the page, and any number of scenes in it.
// Bundled to one file with `node packages/ui/build-standalone.mjs <file>`.
import { Engine, type SimKind, type View } from "./engine.ts";
import { build, type Hooks, type SceneSpec } from "./scenes.ts";
import { groupColour } from "./shapes.ts";
import { simByCode, type SimInfo } from "./sims.ts";

const NARROW = 760;
const TILE_PITCH: readonly number[] = [0.62, 0.1, 0.16, 0.22, 0.34, 0.2, 0.16];

/** A scene in place. `off` takes it away. */
export interface Placed {
  off: () => void;
  zoom: (factor: number) => void;
}

interface Wanted {
  put: (E: Engine) => View;
  view: View | null;
  pins: HTMLElement[];
}

let engine: Engine | null = null;
const wanted = new Set<Wanted>();

function place(w: Wanted): void {
  if (engine) w.view = w.put(engine);
}
function clear(w: Wanted): void {
  if (engine) w.view?.remove();
  w.view = null;
  for (const p of w.pins.splice(0)) p.remove();
}

/** Starts the engine on a canvas. False where WebGL 2 is missing: the page then keeps its text on a plain dark ground. */
export function start(canvas: HTMLCanvasElement, tip: HTMLElement): boolean {
  const make = () => {
    engine = Engine.on(canvas, tip);
    document.documentElement.classList.toggle("no3d", !engine);
    engine?.start();
    for (const w of wanted) place(w);
  };
  canvas.addEventListener("webglcontextlost", (e) => {
    e.preventDefault();
    for (const w of wanted) clear(w);
    engine?.stop();
    engine = null;
  });
  canvas.addEventListener("webglcontextrestored", make);
  make();
  return engine !== null;
}

function hold(w: Wanted): Placed {
  wanted.add(w);
  place(w);
  return {
    off() {
      clear(w);
      wanted.delete(w);
    },
    zoom: (f) => w.view?.zoom(f),
  };
}

/** A scene in an element. */
export function scene(el: HTMLElement, spec: SceneSpec, hooks: Hooks): Placed {
  const w: Wanted = {
    view: null,
    pins: [],
    put(E) {
      const b = build(E, spec, { narrow: innerWidth < NARROW }, hooks);
      const labels = (b.pins ?? []).map((p) => {
        const box = document.createElement("div");
        box.className = p.strong ? "st-pin is-strong" : "st-pin";
        box.setAttribute("aria-hidden", "true");
        const inner = document.createElement("span");
        inner.textContent = p.text;
        box.append(inner);
        el.append(box);
        w.pins.push(box);
        return { p: p.p, el: box };
      });
      const v = E.view(el, { ...b, labels });
      if (b.settle) v.to(b.settle);
      return v;
    },
  };
  return hold(w);
}

/** A small moving illustration of one simulation. */
export function tile(el: HTMLElement, code: string): Placed | null {
  const info = simByCode(code);
  if (!info || info.kind === null) return null;
  const sim: SimKind = info.kind;
  const col = groupColour(info.group);
  return hold({
    view: null,
    pins: [],
    put: (E) => E.view(el, { grab: false, dist: 2.75, yaw: 0.4, pitch: TILE_PITCH[sim] ?? 0.2, spin: 0.08, draw: (v) => E.drawSim(v, sim, col, 1.5, 1, 12_000) }),
  });
}

export const sim = (code: string): SimInfo | undefined => simByCode(code);
