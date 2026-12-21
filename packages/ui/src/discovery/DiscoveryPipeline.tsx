"use client";
// The path from a winning block to a confirmed finding, drawn as a funnel: many candidates enter, each stage lets fewer through,
// and the end of the path is a signature that often never comes. Motion carries the one idea of the page: attrition. A dot that fades
// at a stage is a claim that did not survive it.
//
// It is an illustration of a STANDARD, not a status report, and not a measurement: no count is shown, because none is published, and
// nothing here says that anything is running. Plays once when it scrolls into view; the buttons step it by hand; with reduced motion
// it does not play by itself and the dots simply move. With no script, every stage is printed in order.
import { useCallback, useEffect, useId, useRef, useState } from "react";

import { Button } from "../components/Button.tsx";
import { Icon } from "../components/icons.tsx";
import { STAGES } from "./content.ts";
import { rng } from "./logic.ts";

const W = 980;
const H = 240;
const COL = W / STAGES.length;
const MID = H / 2;
/** Half-height of the funnel at each stage's centre. */
const HALF = [104, 86, 68, 50, 34, 20, 10] as const;
/** How many dots leave after each stage; the last stage keeps one, drawn as an empty ring. Counts of a picture, not of anything real. */
const LEAVE = [16, 10, 6, 4, 3, 2, 1] as const;
const STEP_MS = 2400;

interface Dot {
  x: number;
  y: number;
  exit: number;
}
const DOTS: Dot[] = (() => {
  const r = rng(20261218);
  const out: Dot[] = [];
  LEAVE.forEach((n, exit) => {
    for (let i = 0; i < n; i++) {
      const reach = HALF[exit]! - 7;
      out.push({ x: COL / 2 + (r() - 0.5) * (COL - 34), y: MID + (r() * 2 - 1) * reach, exit });
    }
  });
  return out;
})();

const funnel = (() => {
  const pts = HALF.map((h, s) => [COL * s + COL / 2, h] as const);
  const all = [[0, HALF[0]! + 6] as const, ...pts, [W, HALF[HALF.length - 1]! - 3] as const];
  const top = all.map(([x, h]) => `${x.toFixed(1)} ${(MID - h).toFixed(1)}`);
  const bottom = [...all].reverse().map(([x, h]) => `${x.toFixed(1)} ${(MID + h).toFixed(1)}`);
  return `M ${top.join(" L ")} L ${bottom.join(" L ")} Z`;
})();

export function DiscoveryPipeline() {
  const uid = useId();
  const root = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const started = useRef(false);
  const [ready, setReady] = useState(false);
  const [reduced, setReduced] = useState(false);
  const [stage, setStage] = useState(0);
  const [playing, setPlaying] = useState(false);

  const stop = useCallback(() => {
    clearTimeout(timer.current);
    setPlaying(false);
  }, []);
  const run = useCallback((from: number) => {
    clearTimeout(timer.current);
    setStage(from);
    if (from >= STAGES.length - 1) {
      setPlaying(false);
      return;
    }
    setPlaying(true);
    timer.current = setTimeout(() => run(from + 1), STEP_MS);
  }, []);

  useEffect(() => {
    setReady(true);
    const mq = matchMedia("(prefers-reduced-motion: reduce)");
    setReduced(mq.matches);
    const on = () => setReduced(mq.matches);
    mq.addEventListener("change", on);
    const el = root.current;
    let io: IntersectionObserver | undefined;
    if (el && !mq.matches && typeof IntersectionObserver !== "undefined") {
      io = new IntersectionObserver(
        (entries) => {
          if (entries.some((e) => e.isIntersecting) && !started.current) {
            started.current = true;
            run(0);
          }
        },
        { threshold: 0.4 },
      );
      io.observe(el);
    }
    return () => {
      mq.removeEventListener("change", on);
      io?.disconnect();
      clearTimeout(timer.current);
    };
  }, [run]);

  const go = (s: number) => {
    stop();
    started.current = true;
    setStage(Math.max(0, Math.min(STAGES.length - 1, s)));
  };
  const last = stage === STAGES.length - 1;
  const current = STAGES[stage]!;

  return (
    <div ref={root} className="dsc-pipe" data-ready={ready || undefined} data-stage={stage} data-reduced={reduced || undefined}>
      <svg className="dsc-pipe__svg" viewBox={`0 0 ${W} ${H}`} role="img" aria-label="Illustration of a funnel. Many candidates enter on the left. Each stage lets fewer through. At most one dot reaches the founder's signature at the right, and often none does. It is not a measurement.">
        <path className="dsc-pipe__funnel" d={funnel} />
        {STAGES.map((s, i) => (
          <line key={s.key} className="dsc-pipe__gate" data-on={i === stage || undefined} x1={COL * i + COL / 2} x2={COL * i + COL / 2} y1={MID - HALF[i]! - 4} y2={MID + HALF[i]! + 4} />
        ))}
        <g className="dsc-dots">
          {Array.from({ length: LEAVE.length }, (_, exit) => (
            <g key={exit} className="dsc-dg" data-exit={exit}>
              {DOTS.filter((d) => d.exit === exit).map((d, i) =>
                exit === LEAVE.length - 1 ? (
                  <g key={i} className="dsc-last">
                    <circle className="dsc-last__ring" cx={d.x} cy={MID} r="11" />
                    <circle className="dsc-last__halo" cx={d.x} cy={MID} r="11" />
                  </g>
                ) : (
                  <circle key={i} className="dsc-dot" cx={d.x} cy={d.y} r="4" />
                ),
              )}
            </g>
          ))}
        </g>
      </svg>

      <ol className="dsc-pipe__stages" aria-label="The seven stages">
        {STAGES.map((s, i) => (
          <li key={s.key} className="dsc-stage" data-active={ready && i === stage ? "true" : undefined} data-passed={ready && i < stage ? "true" : undefined}>
            <button type="button" className="dsc-stage__btn" aria-current={ready && i === stage ? "step" : undefined} aria-controls={`${uid}-detail`} onClick={() => go(i)}>
              <span className="dsc-stage__n">{i + 1}</span>
              <Icon name={s.icon} size={20} />
              <span className="dsc-stage__name">{s.name}</span>
            </button>
            {/* Without script every stage is printed in full; with script the detail below shows the current one. */}
            <div className="dsc-stage__static">
              <p className="dsc-stage__ask">{s.ask}</p>
              <p>{s.how}</p>
              {s.tag ? <p className="dsc-stage__tag">{s.tag}</p> : null}
            </div>
          </li>
        ))}
      </ol>

      {ready ? (
        <div className="dsc-pipe__detail" id={`${uid}-detail`} aria-live={playing ? "off" : "polite"}>
          <p className="dsc-eyebrow">
            Stage {stage + 1} of {STAGES.length}
            {current.tag ? ` \u00b7 ${current.tag}` : ""}
          </p>
          <h3 className="dsc-h3">{current.name}</h3>
          <p className="dsc-pipe__ask">{current.ask}</p>
          <p className="dsc-pipe__how">{current.how}</p>
          <div className="dsc-pipe__controls">
            <Button variant="secondary" size="sm" iconStart="arrow-left" disabled={stage === 0} onClick={() => go(stage - 1)}>
              Back
            </Button>
            <Button variant="secondary" size="sm" iconEnd="arrow-right" disabled={last} onClick={() => go(stage + 1)}>
              Next
            </Button>
            {playing ? (
              <Button variant="ghost" size="sm" onClick={stop}>
                Pause
              </Button>
            ) : (
              <Button variant="ghost" size="sm" iconStart="refresh" onClick={() => run(0)}>
                {reduced ? "Step through from the start" : "Play again"}
              </Button>
            )}
          </div>
        </div>
      ) : null}
      <p className="dsc-fine">
        An illustration of the standard, not a measurement: no count is shown because none is published, and the picture does not say that any claim is under way. The ring at the end is where a signature would go. Often nothing reaches it, and that is a normal result.
      </p>
    </div>
  );
}
