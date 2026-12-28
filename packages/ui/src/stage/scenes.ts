// The scenes, described by plain data so that a server page can name one, and turned into a view here. Every scene shows data the page
// also gives as text; the simulations are illustrations and the pages say so.
import type { Engine, Item, SimKind, View, ViewOptions } from "./engine.ts";
import { clamp, mix, PAPER, type Rgb, SIGNAL, TAU, type V3 } from "./math.ts";
import { bell, type Ball, type BlockPlace, blockPlace, brain, chainDust, cubeEdges, cubeFrame, edgeColour, groupColour, haze, LOGO_DOT, net, onSky, pack, people, petal, seal, sky, type Weights } from "./shapes.ts";

export interface SceneBlock {
  h: number;
  /** Colour group of its simulation. */
  g: string;
  /** Table id. */
  id: number;
  name: string;
  shares: number;
  when: string;
}
export interface ScenePerson {
  address: string;
  value: number;
  title: string;
  lines: string[];
  label?: string;
}
export interface SceneModel {
  code: string;
  name: string;
  short: string;
  group: string;
  weights: Weights;
  lines: string[];
  dim?: boolean;
}
export type SceneStar = readonly [ra: number, dec: number, known: number, tic: number];

export type SceneSpec =
  | { kind: "haze" }
  | { kind: "bell" }
  | { kind: "seal"; centre?: boolean }
  | { kind: "sim"; sim: SimKind; group: string }
  | { kind: "tour"; sims: readonly { sim: SimKind; group: string; name: string }[] }
  | { kind: "chain"; blocks: readonly SceneBlock[]; only?: number }
  | { kind: "block"; h: number; sim: SimKind | null; group: string; mine: readonly boolean[]; near: readonly SceneBlock[] }
  | { kind: "people"; people: readonly ScenePerson[]; focus?: number; newest?: number }
  | { kind: "brain"; models: readonly SceneModel[]; done: number; window: number }
  | { kind: "model"; weights: Weights }
  | { kind: "sky"; stars: readonly SceneStar[] };

export interface Hooks {
  go: (href: string) => void;
  /** Writes under the scene what is being shown (the tour of the simulations). */
  caption?: (text: string) => void;
}

/** Where the scene stands, for a wide screen and for a phone. */
export interface Place {
  narrow: boolean;
}

export interface Built extends ViewOptions {
  /** The camera starts at the options above and goes here. */
  settle?: Partial<{ yaw: number; pitch: number; dist: number; ox: number; oy: number; target: V3 }>;
  /** Texts pinned to the scene. */
  pins?: { p: V3; text: string; strong?: boolean }[];
}

const SIM_PITCH: readonly number[] = [0.62, 0.1, 0.16, 0.22, 0.34, 0.2, 0.16];
export const simPitch = (k: SimKind): number => SIM_PITCH[k] ?? 0.2;

/* ---- pieces several scenes share ---- */
interface Chain {
  places: BlockPlace[];
  items: Item[];
  cubes: ReturnType<Engine["cubes"]>;
  version: string;
}

/** The spiral of blocks, built again only when the list changes. */
export function chainOf(E: Engine, blocks: readonly SceneBlock[]): Chain {
  const version = `${blocks[0]?.h ?? 0}-${blocks[blocks.length - 1]?.h ?? 0}`;
  const had = E.shared.get("chain") as Chain | undefined;
  if (had?.version === version) return had;
  if (had) E.gl.deleteVertexArray(had.cubes.vao);
  const most = blocks.reduce((m, b) => Math.max(m, b.shares), 0);
  const places = blocks.map((b, i) => blockPlace(i, blocks.length, b.shares, most));
  const thick = Math.min(0.148, (6.4 / Math.max(1, blocks.length)) * 42 * 0.92);
  const made: Chain = {
    version,
    places,
    cubes: E.cubes(places.map((q, i) => ({ p: q.p, s: [0.185, thick, q.length], r: q.angle, c: i === blocks.length - 1 ? SIGNAL : groupColour(blocks[i]!.g) }))),
    items: places.map((q, i) => {
      const b = blocks[i]!;
      return { p: q.p, e: q.ends, r: 0.085, hit: 4, tip: { title: `Block ${b.h.toLocaleString("en-US")}`, lines: [b.name, `${b.shares.toLocaleString("en-US")} paid ${b.shares === 1 ? "share" : "shares"}`, b.when] } };
    }),
  };
  E.shared.set("chain", made);
  return made;
}

export const glass = (E: Engine) => E.once("glass", () => E.ribbons(cubeEdges().map(([a, b]) => ({ a, b, c: PAPER, o: 0.62, w: 1.3, flow: -1 }))));

export function crowdOf(E: Engine, list: readonly ScenePerson[]): { balls: Ball[]; items: Item[]; key: string } {
  const key = `people:${list.length}:${list.map((p) => Math.round(p.value / 1e6)).join(",")}`;
  return E.once(key, () => {
    const balls = pack(list.map((p) => p.value));
    return { key, balls, items: balls.map((b, i) => ({ p: b.p, r: b.r, hit: 8, tip: { title: list[i]!.title, lines: list[i]!.lines } })) };
  });
}

let flowSeed = 0;
const flow = () => (flowSeed = (flowSeed + 0.618034) % 1);
const link = (a: V3, b: V3, w: number, k = 1, dim = 1) => {
  const v = Math.abs(w);
  return { a, b, c: edgeColour(w), o: (0.05 + 0.5 * v) * dim, w: (0.8 + 2.2 * v) * k, flow: flow() };
};

export const brainKey = (models: readonly SceneModel[]): string => models.map((m) => `${m.code}:${m.weights.weights.length}:${m.weights.weights[0] ?? 0}`).join("|");
export const brainLinks = (E: Engine, models: readonly SceneModel[]) =>
  E.once(`links:${brainKey(models)}`, () => E.ribbons(models.flatMap((m, i) => net(m.weights, petal(i, models.length)).edges.map((e) => link(e.a, e.b, e.w, 0.8, m.dim ? 0.35 : 1)))));
export const brainDust = (E: Engine, models: readonly SceneModel[]) => E.become(`brain:${brainKey(models)}`, () => brain(models.map((m) => ({ weights: m.weights, colour: groupColour(m.dim ? "science" : m.group) }))));

export const skyItems = (E: Engine, stars: readonly SceneStar[]): Item[] =>
  E.once(`stars:${stars.length}`, () => stars.map((s) => ({ p: onSky(s[0], s[1]), r: 0.02, hit: 7, tip: { title: `TIC ${s[3]}`, lines: [s[2] ? "Known object found again" : "Searched, nothing new"] } })));
export const skyDust = (E: Engine, stars: readonly SceneStar[]) => E.become(`sky:${stars.length}`, () => sky(stars.map((s) => [s[0], s[1], s[2]] as const)));

/* ---- one scene per subject ---- */
export function build(E: Engine, spec: SceneSpec, at: Place, hooks: Hooks): Built {
  const n = at.narrow;
  const side = (ox: number, oyNarrow: number, oy = 0) => ({ ox: n ? 0 : ox, oy: n ? oyNarrow : oy });
  switch (spec.kind) {
    case "haze": {
      const c = E.become("haze", haze);
      return { dist: 8, spin: 0.03, grab: false, draw: (v, dt) => E.drawCloud(v, c, dt, 0.7) };
    }
    case "bell": {
      const c = E.become("bell", bell);
      return {
        dist: 11,
        pitch: -0.02,
        ...side(0.34, 0.34, 0.1),
        spin: 0,
        settle: { dist: n ? 9.4 : 8.4, pitch: 0.1, target: n ? [0.72, 0.1, 0] : [0, 0.1, 0] },
        draw(v, dt) {
          sway(E, v, dt);
          E.drawCloud(v, c, dt);
          E.drawAnomaly(v, LOGO_DOT, 0.27 * breath(E));
        },
      };
    }
    case "seal": {
      const c = E.become("seal", seal);
      return {
        dist: 9,
        pitch: 0.5,
        yaw: 0.5,
        ...side(spec.centre ? 0.04 : 0.4, 0.36, spec.centre ? 0.2 : 0.06),
        spin: 0.1,
        minDist: 3.4,
        maxDist: 12,
        settle: { dist: n ? 7.6 : spec.centre ? 7.4 : 6.4, pitch: 0.3 },
        draw(v, dt) {
          E.drawCloud(v, c, dt);
          E.drawAnomaly(v, [0, 0, 0], 0.15 * breath(E));
        },
      };
    }
    case "sim": {
      const col = groupColour(spec.group);
      return {
        dist: 5,
        yaw: 0.4,
        pitch: simPitch(spec.sim),
        ...side(0.38, 0.34, 0.05),
        spin: 0.08,
        settle: { dist: n ? 3.6 : 3 },
        draw: (v) => E.drawSim(v, spec.sim, col),
      };
    }
    case "tour": {
      let k = 0;
      let since = E.time;
      const list = spec.sims;
      const say = () => hooks.caption?.(`${list[k]?.name ?? ""}, animated illustration`);
      say();
      return {
        dist: 5,
        pitch: 0.75,
        ...side(0.38, 0.34, 0.06),
        settle: { dist: n ? 4.4 : 3.9 },
        draw(v) {
          const q = (E.time - since) / 9;
          if (!E.still && q > 1) {
            since = E.time;
            k = (k + 1) % list.length;
            say();
          }
          const s = list[k];
          if (!s) return;
          v.goal.pitch = simPitch(s.sim);
          E.drawSim(v, s.sim, groupColour(s.group), E.still ? 1 : clamp(Math.min(q * 5, (1 - q) * 7), 0, 1), 1.25);
        },
      };
    }
    case "chain": {
      const c = E.become("chain", chainDust);
      const T = chainOf(E, spec.blocks);
      T.cubes.fade((i) => (!spec.only || spec.blocks[i]!.id === spec.only ? 1 : 0.13));
      const last = T.places[T.places.length - 1];
      const first = T.places[0];
      const grown = E.shared.get("chain-grown") === true;
      let g = grown || E.still ? 1 : 0;
      E.shared.set("chain-grown", true);
      return {
        dist: grown ? 11 : 15,
        pitch: grown ? 0.3 : 0.5,
        ...side(0.36, 0.3),
        minDist: 3.6,
        maxDist: 18,
        spin: 0.05,
        items: T.items,
        pick: (i) => hooks.go(`/block/${spec.blocks[i]!.h}`),
        settle: { dist: n ? 12.4 : 10.6, pitch: 0.28 },
        pins: [
          ...(first ? [{ p: [0, first.p[1] - 0.3, 0] as V3, text: spec.blocks[0]!.h === 0 ? "Genesis" : `Block ${spec.blocks[0]!.h.toLocaleString("en-US")}`, strong: true }] : []),
          ...(last ? [{ p: [last.p[0] * 1.1, last.p[1] + 0.42, last.p[2] * 1.1] as V3, text: `Block ${spec.blocks[spec.blocks.length - 1]!.h.toLocaleString("en-US")}`, strong: true }] : []),
        ],
        draw(v, dt) {
          g = Math.min(1, g + dt * 0.55);
          E.drawCubes(v, T.cubes, g, Math.hypot(...v.eye) - 0.6, 4.6);
          E.drawCloud(v, c, dt);
          if (last) E.drawAnomaly(v, [last.p[0], last.p[1] + 0.12, last.p[2]], 0.05 * breath(E));
          if (v.hover !== null) E.drawGlow(v, T.places[v.hover]!.p, 0.16);
        },
      };
    }
    case "block": {
      const c = E.become("cube", cubeFrame);
      const col = groupColour(spec.group);
      const orbit = spec.mine.map((mine, i) => {
        const ring = Math.floor(i / 40);
        const k = Math.min(40, spec.mine.length - ring * 40);
        const a = ((i % 40) / k) * TAU + ring * 0.3;
        const R = 2.1 + ring * 0.26;
        return { p: [R * Math.cos(a), -0.05 + ring * 0.02, R * Math.sin(a)] as V3, s: [0.075, 0.075, 0.075] as V3, r: -a, c: mine ? PAPER : col, a: mine ? 1 : 0.55 };
      });
      const shares = orbit.length ? E.cubes(orbit) : null;
      const place = (b: SceneBlock): V3 => [(b.h - spec.h) * 4.6, 0, 0];
      const near = spec.near.length ? E.cubes(spec.near.map((b) => ({ p: place(b), s: [1.5, 1.5, 1.5] as V3, c: groupColour(b.g), a: 0.3 }))) : null;
      return {
        dist: 12,
        pitch: 0.7,
        yaw: -0.5,
        ...side(0.4, 0.36, 0.06),
        spin: 0.1,
        minDist: 3,
        maxDist: 14,
        items: spec.near.map((b) => ({ p: place(b), r: 0.8, tip: { title: `Block ${b.h.toLocaleString("en-US")}`, lines: [b.name] } })),
        pick: (i) => hooks.go(`/block/${spec.near[i]!.h}`),
        settle: { dist: n ? 6.8 : 6.1, pitch: 0.3 },
        draw(v, dt) {
          if (near) E.drawCubes(v, near, 1, 7, 9);
          if (shares) E.drawCubes(v, shares, 1, 7, 6);
          E.drawCloud(v, c, dt);
          if (spec.sim === null) E.drawAnomaly(v, [0, 0, 0], 0.3);
          else E.drawSim(v, spec.sim, col);
          E.drawRibbons(v, glass(E));
        },
      };
    }
    case "people": {
      const crowd = crowdOf(E, spec.people);
      const c = E.become(crowd.key, () => people(crowd.balls));
      const focus = spec.focus === undefined ? undefined : crowd.balls[spec.focus];
      const newest = spec.newest === undefined ? undefined : crowd.balls[spec.newest];
      return {
        dist: focus ? 8 : 10,
        pitch: focus ? 0.2 : 0.5,
        ...(focus ? side(0.42, 0.34, 0.1) : side(0.36, 0.3)),
        spin: focus ? 0.12 : 0.09,
        minDist: focus ? 0.5 : 3,
        maxDist: 12,
        items: crowd.items,
        pick: (i) => hooks.go(`/address/${spec.people[i]!.address}`),
        settle: focus ? { target: focus.p, dist: Math.max(1.5, focus.r * 5.2) } : { dist: n ? 6.8 : 6, pitch: 0.2 },
        pins: focus ? [] : spec.people.flatMap((p, i) => (p.label && crowd.balls[i] ? [{ p: crowd.balls[i]!.p, text: p.label, strong: true }] : [])),
        draw(v, dt) {
          E.drawCloud(v, c, dt);
          if (focus) E.drawGlow(v, focus.p, focus.r * 0.3, SIGNAL);
          else if (newest) E.drawAnomaly(v, newest.p, newest.r);
          if (v.hover !== null) {
            const b = crowd.balls[v.hover];
            if (b) E.drawGlow(v, b.p, b.r * 0.9);
          }
        },
      };
    }
    case "brain": {
      const c = brainDust(E, spec.models);
      const links = brainLinks(E, spec.models);
      const { done, window: size } = spec;
      const ring = E.once(`ring:${done}:${size}`, () =>
        E.ribbons(
          Array.from({ length: size }, (_, i) => {
            const a = -Math.PI / 2 + (i / size) * TAU;
            const on = i < done;
            const l = on ? 0.26 : 0.12;
            return { a: [3.75 * Math.cos(a), -0.95, 3.75 * Math.sin(a)] as V3, b: [(3.75 + l) * Math.cos(a), -0.95, (3.75 + l) * Math.sin(a)] as V3, c: PAPER, o: on ? 0.8 : 0.16, w: 1.4, flow: -1 };
          }),
        ),
      );
      const an = -Math.PI / 2 + ((done - 1) / size) * TAU;
      const count = spec.models.length;
      return {
        dist: 13,
        pitch: 1.1,
        ...side(0.26, 0.3, 0.12),
        target: [0, -0.2, 0],
        spin: 0.07,
        minPitch: 0.05,
        items: spec.models.map((m, i) => ({ p: petal(i, count)(0.35, 0, 0), r: 0.75, tip: { title: m.name, lines: m.lines } })),
        pick: (i) => hooks.go(`/ai/${spec.models[i]!.code}`),
        settle: { dist: n ? 13.4 : 9.8, pitch: 0.5 },
        pins: spec.models.map((m, i) => ({ p: petal(i, count)(-0.14, 0, 1.25), text: m.short, strong: true })),
        draw(v, dt) {
          E.drawCloud(v, c, dt);
          E.drawRibbons(v, ring);
          E.drawRibbons(v, links, clamp(c.t * 1.6 - 0.6, 0, 1));
          E.drawAnomaly(v, [3.88 * Math.cos(an), -0.95, 3.88 * Math.sin(an)], 0.07 * breath(E));
        },
      };
    }
    case "model": {
      const g = net(spec.weights, (u, x, y) => [(u - 0.5) * 4.6, y * 1.5, x * 1.5]);
      const links = E.ribbons(g.edges.map((e) => link(e.a, e.b, e.w, 1.3)));
      const answer = g.nodes[g.nodes.length - 1]!;
      const dots = E.balls([...g.nodes.map((q) => ({ p: q.p, r: q.r * 1.35, c: (q.layer === 2 ? SIGNAL : PAPER) as Rgb })), { p: answer.p, r: 0.16, c: SIGNAL, a: 2 }]);
      const c = E.become("haze", haze);
      const { dim, hidden } = spec.weights;
      return {
        dist: 10,
        pitch: 0.5,
        yaw: 0.9,
        ...side(0.36, 0.38, 0.08),
        spin: 0.12,
        minDist: 2.5,
        maxDist: 12,
        settle: { dist: n ? 6.6 : 5.9, pitch: 0.22, yaw: 0.45 },
        pins: [{ p: [-2.3, -1.75, 0], text: `${dim} inputs` }, ...(hidden ? [{ p: [0.23, -1.35, 0] as V3, text: `${hidden} hidden units` }] : []), { p: [2.3, -0.38, 0], text: "answer", strong: true }],
        draw(v, dt) {
          E.drawCloud(v, c, dt, 0.6);
          E.drawRibbons(v, links);
          E.drawBalls(v, dots);
        },
      };
    }
    case "sky": {
      const c = skyDust(E, spec.stars);
      const items = skyItems(E, spec.stars);
      return {
        dist: 11,
        pitch: 0.5,
        ...side(0.4, 0.32),
        spin: 0.05,
        minDist: 3,
        maxDist: 12,
        items,
        pick: (i) => hooks.go(`/research/star/${spec.stars[i]![3]}`),
        settle: { dist: n ? 7.4 : 6.6, pitch: 0.22 },
        draw(v, dt) {
          E.drawCloud(v, c, dt);
          if (v.hover !== null) E.drawAnomaly(v, items[v.hover]!.p, 0.045);
        },
      };
    }
  }
}

/** The anomaly breathes, slowly. */
export const breath = (E: Engine): number => (E.still ? 1 : 1 + 0.04 * Math.sin(E.time * 2.2));

/** The logo keeps facing the reader: it comes back after a drag and sways a little. */
export function sway(E: Engine, v: View, dt: number): void {
  if (v.dragging || Math.abs(v.drift) > 0.0004) return;
  const face = Math.round(v.goal.yaw / TAU) * TAU;
  v.goal.yaw = mix(v.goal.yaw, face + (E.still ? 0 : Math.sin(E.time * 0.28) * 0.34), E.still ? 1 : Math.min(1, dt * 0.9));
}
