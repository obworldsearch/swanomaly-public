"use client";
// The React side of the stage engine. `StageRoot` holds the one canvas behind the page and lives in the layout, so the particles of a page
// become those of the next one. `Stage` is a full-width scene with its text; `Story` is a scene that changes as the page scrolls. The
// engine starts after the first paint: the text is there first, with or without WebGL.
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";

import { Engine, type SimKind, type View } from "./engine.ts";
import { clamp, TAU, type V3 } from "./math.ts";
import { brainDust, brainLinks, breath, build, chainOf, crowdOf, glass, type SceneBlock, type SceneModel, type ScenePerson, type SceneSpec, type SceneStar, skyDust, skyItems, sway } from "./scenes.ts";
import { bell, chainDust, cubeFrame, groupColour, LOGO_DOT, people } from "./shapes.ts";

interface Root {
  engine: Engine | null;
  go: (href: string) => void;
}
const Ctx = createContext<Root>({ engine: null, go: () => undefined });
export const useStageRoot = (): Root => useContext(Ctx);

const NARROW = 760;

/** `pace` limits the pictures a second (0 holds the scenes still); `light` asks for the thrifty graphics card. Both are for the miner app. */
export function StageRoot({ navigate, pace = Infinity, light = false, children }: { navigate?: (href: string) => void; pace?: number; light?: boolean; children: ReactNode }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const tip = useRef<HTMLDivElement>(null);
  const [engine, setEngine] = useState<Engine | null>(null);
  const [life, setLife] = useState(0);
  const nav = useRef(navigate);
  useEffect(() => {
    nav.current = navigate;
  }, [navigate]);
  useEffect(() => {
    const el = canvas.current;
    if (!el || !tip.current) return;
    let made: Engine | null = null;
    // After the first paint: the scene never delays the text.
    const t = setTimeout(() => {
      made = tip.current ? Engine.on(el, tip.current, light) : null;
      document.documentElement.classList.toggle("no3d", !made);
      made?.start();
      setEngine(made);
    }, 30);
    const lost = (e: Event) => {
      e.preventDefault();
      made?.stop();
      setEngine(null);
    };
    // The graphics card came back: everything is built again.
    const back = () => setLife((n) => n + 1);
    el.addEventListener("webglcontextlost", lost);
    el.addEventListener("webglcontextrestored", back);
    return () => {
      clearTimeout(t);
      el.removeEventListener("webglcontextlost", lost);
      el.removeEventListener("webglcontextrestored", back);
      made?.stop();
      setEngine(null);
    };
  }, [life, light]);
  useEffect(() => {
    if (engine) engine.pace = pace;
  }, [engine, pace]);
  const go = useCallback((href: string) => (nav.current ? nav.current(href) : window.location.assign(href)), []);
  const value = useMemo(() => ({ engine, go }), [engine, go]);
  return (
    <Ctx.Provider value={value}>
      <canvas ref={canvas} className="st-canvas" aria-hidden="true" />
      {children}
      <div ref={tip} className="st-tip" aria-hidden="true" />
    </Ctx.Provider>
  );
}

function pin(el: HTMLElement, text: string, strong: boolean | undefined): HTMLElement {
  const box = document.createElement("div");
  box.className = strong ? "st-pin is-strong" : "st-pin";
  box.setAttribute("aria-hidden", "true");
  const inner = document.createElement("span");
  inner.textContent = text;
  box.append(inner);
  el.append(box);
  return box;
}

/** Puts a scene in an element for as long as the element is there. */
export function useScene(ref: React.RefObject<HTMLElement | null>, spec: SceneSpec, key: string, caption?: (s: string) => void): React.RefObject<View | null> {
  const { engine, go } = useStageRoot();
  const view = useRef<View | null>(null);
  const latest = useRef(spec);
  latest.current = spec;
  const say = useRef(caption);
  say.current = caption;
  useEffect(() => {
    const el = ref.current;
    if (!engine || !el) return;
    const b = build(engine, latest.current, { narrow: innerWidth < NARROW }, { go, caption: (s) => say.current?.(s) });
    const before = view.current;
    const pins = (b.pins ?? []).map((p) => ({ p: p.p, el: pin(el, p.text, p.strong) }));
    const v = engine.view(el, { ...b, labels: pins });
    if (b.settle) v.to(b.settle);
    // New data in the same scene: the camera stays where the reader left it.
    if (before && before.el === el) {
      v.yaw = before.yaw;
      v.pitch = before.pitch;
      v.dist = before.dist;
      v.goal = { ...before.goal };
    }
    view.current = v;
    return () => {
      v.remove();
      for (const p of pins) p.el.remove();
    };
  }, [engine, go, ref, key]);
  return view;
}

export interface StageProps {
  scene: SceneSpec;
  /** Changes when the scene must be built again. */
  sceneKey?: string;
  /** A sentence that says what is drawn. */
  hint?: ReactNode;
  size?: "full" | "short" | "band";
  zoom?: boolean;
  className?: string;
  children: ReactNode;
}

export function Stage({ scene, sceneKey, hint, size = "full", zoom = false, className, children }: StageProps) {
  const el = useRef<HTMLDivElement>(null);
  const [caption, setCaption] = useState<string | null>(null);
  const view = useScene(el, scene, sceneKey ?? scene.kind, setCaption);
  const { engine } = useStageRoot();
  return (
    <div ref={el} className={`stage is-${size}${className ? ` ${className}` : ""}`} data-theme="ink">
      <div className="stage__in rise">{children}</div>
      {zoom && engine ? (
        <div className="stage__zoom solid">
          <button type="button" onClick={() => view.current?.zoom(0.72)} aria-label="Closer">
            +
          </button>
          <button type="button" onClick={() => view.current?.zoom(1.38)} aria-label="Further">
            −
          </button>
        </div>
      ) : null}
      {hint || caption ? <p className="stage__hint">{hint ?? caption}</p> : null}
    </div>
  );
}

/** A small moving illustration of one simulation. */
export function SimTile({ sim, group, dist = 2.75 }: { sim: SimKind; group: string; dist?: number }) {
  const el = useRef<HTMLDivElement>(null);
  const { engine } = useStageRoot();
  useEffect(() => {
    if (!engine || !el.current) return;
    const col = groupColour(group);
    const v = engine.view(el.current, { grab: false, dist, yaw: 0.4, pitch: [0.62, 0.1, 0.16, 0.22, 0.34, 0.2, 0.16][sim] ?? 0.2, spin: 0.08, draw: (w) => engine.drawSim(w, sim, col, 1.5, 1, 12_000) });
    return () => v.remove();
  }, [engine, sim, group, dist]);
  return <div ref={el} className="st-tile" aria-hidden="true" />;
}

/* ---- the story of a page ---- */
export type StoryShape = "bell" | "cube" | "chain" | "people" | "brain" | "sky";

export interface StoryProps {
  /** One shape per beat, in order. */
  shapes: readonly StoryShape[];
  /** The simulation inside the cube. */
  sim?: { sim: SimKind; group: string } | null;
  blocks?: readonly SceneBlock[];
  people?: readonly ScenePerson[];
  newest?: number;
  models?: readonly SceneModel[];
  stars?: readonly SceneStar[];
  /** Beats, each a `Beat`. */
  children: ReactNode;
}

interface Shot {
  dist: number;
  pitch: number;
  ox: number;
  oy: number;
  target: V3;
}
const SHOTS: Record<StoryShape, Shot> = {
  bell: { dist: 8.4, pitch: 0.1, ox: 0.36, oy: 0.1, target: [0, 0.1, 0] },
  cube: { dist: 6.2, pitch: 0.3, ox: 0.42, oy: 0.04, target: [0, 0, 0] },
  chain: { dist: 11.4, pitch: 0.3, ox: 0.42, oy: 0, target: [0, 0, 0] },
  people: { dist: 6.6, pitch: 0.22, ox: 0.4, oy: 0, target: [0, 0, 0] },
  brain: { dist: 8.6, pitch: 0.62, ox: 0.4, oy: 0, target: [0, -0.2, 0] },
  sky: { dist: 7.4, pitch: 0.25, ox: 0.42, oy: 0, target: [0, 0, 0] },
};

export function Beat({ right = false, children }: { right?: boolean; children: ReactNode }) {
  return (
    <div className={right ? "beat is-right" : "beat"} data-beat={right ? "right" : "left"}>
      <div>{children}</div>
    </div>
  );
}

export function Story(props: StoryProps) {
  const root = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const { engine: E, go } = useStageRoot();
  const data = useRef(props);
  data.current = props;
  useEffect(() => {
    const el = stage.current;
    if (!E || !el || !root.current) return;
    const beats = Array.from(root.current.querySelectorAll<HTMLElement>("[data-beat]"));
    const narrow = innerWidth < NARROW;
    const D = () => data.current;
    const shows: Record<StoryShape, number> = { bell: 0, cube: 0, chain: 0, people: 0, brain: 0, sky: 0 };
    let now = -1;
    let shape: StoryShape = "bell";
    let at: V3 = LOGO_DOT;
    let size = 0.01;
    const usable = (s: StoryShape): StoryShape => {
      const d = D();
      if (s === "chain") return d.blocks?.length ? s : "bell";
      if (s === "people") return d.people?.length ? s : "bell";
      if (s === "brain") return d.models?.length ? s : "bell";
      if (s === "sky") return d.stars?.length ? s : "bell";
      return s;
    };
    const wear = (s: StoryShape) => {
      const d = D();
      switch (s) {
        case "bell":
          return E.become("bell", bell);
        case "cube":
          return E.become("cube", cubeFrame);
        case "chain":
          return E.become("chain", chainDust);
        case "people": {
          const c = crowdOf(E, d.people!);
          return E.become(c.key, () => people(c.balls));
        }
        case "brain":
          return brainDust(E, d.models!);
        case "sky":
          return skyDust(E, d.stars!);
      }
    };
    /** The one orange point: where it goes in each shape. */
    const mark = (s: StoryShape): [V3, number] => {
      const d = D();
      if (s === "bell") return [LOGO_DOT, 0.27];
      if (s === "cube") return [[1.12, 1.12, 1.12], 0.055];
      if (s === "chain") {
        const p = chainOf(E, d.blocks!).places.at(-1)!.p;
        return [[p[0], p[1] + 0.12, p[2]], 0.09];
      }
      if (s === "people") {
        const b = crowdOf(E, d.people!).balls[d.newest ?? 0];
        return b ? [b.p, b.r * 1.05] : [[0, 0, 0], 0.001];
      }
      return s === "brain" ? [[0, 0.05, 0], 0.1] : [[0, 0, 0], 0.001];
    };
    const v = E.view(el, {
      dist: 11,
      pitch: -0.02,
      ox: 0.3,
      spin: 0.05,
      maxDist: 14,
      pick(i) {
        const d = D();
        if (shape === "chain") go(`/block/${d.blocks![i]!.h}`);
        else if (shape === "people") go(`/address/${d.people![i]!.address}`);
        else if (shape === "sky") go(`/research/star/${d.stars![i]![3]}`);
      },
      draw(w, dt) {
        const mid = innerHeight / 2;
        let i = 0;
        let near = Infinity;
        beats.forEach((b, k) => {
          const r = b.getBoundingClientRect();
          const far = Math.abs(r.top + r.height / 2 - mid);
          if (far < near) {
            near = far;
            i = k;
          }
        });
        if (i !== now) {
          const first = now < 0;
          now = i;
          shape = usable(D().shapes[i] ?? "bell");
          const s = SHOTS[shape];
          // The subject stands where the text is not.
          const right = beats[i]?.dataset.beat === "right";
          if (narrow) w.to({ ...s, ox: 0, oy: i ? 0.4 : 0.34, dist: s.dist * (i ? 1.05 : 1.12), target: shape === "bell" ? [0.72, 0.1, 0] : s.target });
          else w.to({ ...s, ox: right ? -s.ox : s.ox });
          wear(shape);
          w.spin = shape === "bell" ? 0 : 0.07;
          w.hover = null;
          w.items = shape === "chain" ? chainOf(E, D().blocks!).items : shape === "people" ? crowdOf(E, D().people!).items : shape === "sky" ? skyItems(E, D().stars!) : null;
          if (!w.items) w.el.style.cursor = "";
          if (first) {
            [at] = mark(shape);
            w.goal.yaw = w.yaw = 0;
          }
        }
        if (shape === "bell") sway(E, w, dt);
        for (const k of ["cube", "chain", "brain"] as const) shows[k] = E.still ? Number(k === shape) : clamp(shows[k] + (k === shape ? 1 : -1.6) * dt * 0.75, 0, 1);
        const [to, r] = mark(shape);
        const q = E.still ? 1 : 1 - Math.exp(-dt * 2.6);
        at = [at[0] + (to[0] - at[0]) * q, at[1] + (to[1] - at[1]) * q, at[2] + (to[2] - at[2]) * q];
        size += (r - size) * q;
        const d = D();
        if (shows.chain > 0.01 && d.blocks?.length) E.drawCubes(w, chainOf(E, d.blocks).cubes, shows.chain, Math.hypot(...w.eye) - 0.9, 5);
        if (E.cloud) E.drawCloud(w, E.cloud, dt);
        if (shows.brain > 0.01 && d.models?.length) E.drawRibbons(w, brainLinks(E, d.models), shows.brain);
        if (shows.cube > 0.01) {
          if (d.sim) E.drawSim(w, d.sim.sim, groupColour(d.sim.group), shows.cube);
          E.drawRibbons(w, glass(E), shows.cube);
        }
        if (size > 0.008) E.drawAnomaly(w, at, size * breath(E));
      },
    });
    v.goal.yaw = Math.round(v.yaw / TAU) * TAU;
    return () => v.remove();
  }, [E, go]);
  return (
    <div ref={root} className="story" data-theme="ink">
      <div ref={stage} className="story__pin" />
      <div className="story__beats">{props.children}</div>
    </div>
  );
}
