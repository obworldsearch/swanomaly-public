"use client";
// "Watch a proof replayed": pick one of a few recorded blocks and follow it through five stages (the winning attempt, its public
// nonce, the replay by independent nodes, the comparison, the verdict). Every figure is the recorded block's own, labelled as
// recorded; the three nodes are an illustration of what every full node does, and the page says so. Nothing runs the simulator.
//
// Accessible by construction: the block is chosen with native radio buttons, the controls are buttons, the current step is
// announced through a polite live region, and the final state is the markup the server sends, so with no script, or with
// reduced motion, the whole proof is simply there and the buttons step through it by hand.
import { useCallback, useEffect, useRef, useState } from "react";

import { Button, Hash, ProofStatus } from "@swanomaly/ui/components";

import { LAST_STAGE, NODE_NAMES, STAGES, STAGE_MS, nextStage, nodeProgress, prevStage, stageState, truncate } from "@/lib/proofs";
import { RECORDED_PROOFS, type RecordedProof } from "@/lib/recorded";
import { GROUP_SHORT, groupOfTable } from "@/lib/scene";
import { LAUNCH_TABLES } from "@/lib/site";

const tableOf = (id: number) => LAUNCH_TABLES.find((t) => t.id === id);
const label = (p: RecordedProof) => `Block ${p.height} · ${tableOf(p.tableId)?.code ?? p.tableId}`;

export function ProofReplay() {
  const [index, setIndex] = useState(0);
  const [stage, setStage] = useState(LAST_STAGE);
  const [playing, setPlaying] = useState(false);
  const [elapsed, setElapsed] = useState(STAGE_MS[2]!);
  const [reduced, setReduced] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const raf = useRef(0);
  const proof = RECORDED_PROOFS[index]!;
  const table = tableOf(proof.tableId);
  const group = groupOfTable(proof.tableId);

  useEffect(() => {
    const mq = matchMedia("(prefers-reduced-motion: reduce)");
    setReduced(mq.matches);
    const on = () => setReduced(mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);

  const clear = useCallback(() => {
    clearTimeout(timer.current);
    cancelAnimationFrame(raf.current);
  }, []);
  useEffect(() => clear, [clear]);

  // The replay stage fills the three node bars over its duration.
  const animateNodes = useCallback(() => {
    const start = performance.now();
    const step = (t: number) => {
      const e = t - start;
      setElapsed(Math.min(STAGE_MS[2]!, e));
      if (e < STAGE_MS[2]!) raf.current = requestAnimationFrame(step);
    };
    setElapsed(0);
    raf.current = requestAnimationFrame(step);
  }, []);

  const goTo = useCallback(
    (s: number, auto: boolean) => {
      clear();
      setStage(s);
      if (s === 2) {
        if (auto) animateNodes();
        else setElapsed(STAGE_MS[2]!);
      }
      if (s > 2) setElapsed(STAGE_MS[2]!);
      if (auto && s < LAST_STAGE) timer.current = setTimeout(() => goTo(nextStage(s), true), STAGE_MS[s]);
      else setPlaying(false);
    },
    [animateNodes, clear],
  );

  const play = () => {
    setPlaying(true);
    if (reduced) {
      // Reduced motion: no timers, no moving bars; the button steps through the proof.
      setPlaying(false);
      setStage((s) => (s >= LAST_STAGE ? 0 : nextStage(s)));
      setElapsed(STAGE_MS[2]!);
      return;
    }
    goTo(0, true);
  };

  const pick = (i: number) => {
    clear();
    setIndex(i);
    setPlaying(false);
    setStage(LAST_STAGE);
    setElapsed(STAGE_MS[2]!);
  };

  const done = stage >= LAST_STAGE;
  const here = STAGES[stage]!;
  const nodeDigest = proof.traceDigest;

  return (
    <div className="replay" data-stage={stage} data-playing={playing || undefined}>
      <fieldset className="replay-pick">
        <legend>Pick a recorded block</legend>
        <div className="replay-chips">
          {RECORDED_PROOFS.map((p, i) => {
            const g = groupOfTable(p.tableId);
            return (
              <label key={p.height} className={`replay-chip fam-${g ?? "none"}`}>
                <input type="radio" name="recorded-block" value={p.height} checked={i === index} onChange={() => pick(i)} />
                <span className="replay-chip-face">
                  <span className="replay-chip-swatch" aria-hidden="true" />
                  <span>{label(p)}</span>
                </span>
              </label>
            );
          })}
        </div>
      </fieldset>

      <div className="replay-grid">
        <ol className="replay-steps" aria-label="Stages of the replay">
          {STAGES.map((s, i) => {
            const state = stageState(i, stage);
            return (
              <li key={s.id} data-state={state} aria-current={state === "active" ? "step" : undefined}>
                <span className="replay-n" aria-hidden="true">
                  {state === "done" ? <span className="replay-tick" /> : String(i + 1).padStart(2, "0")}
                </span>
                <div>
                  <p className="replay-step-title">{s.title}</p>
                  <p className="replay-step-text">{s.text}</p>
                </div>
              </li>
            );
          })}
        </ol>

        <div className="replay-panel">
          <div className={`replay-head fam-${group ?? "none"}`}>
            <p className="replay-recorded">
              <span className="replay-rec-dot" aria-hidden="true" />
              Recorded block, not the live chain
            </p>
            <p className="replay-table">
              <span className="replay-chip-swatch" aria-hidden="true" />
              <span>
                {table ? `${table.code} · ${table.name}` : `Table ${proof.tableId}`}
                {group ? <span className="sr-only">, family {GROUP_SHORT[group]}</span> : null}
              </span>
            </p>
          </div>

          <dl className="replay-rows">
            <div>
              <dt>Block</dt>
              <dd>{proof.height.toLocaleString("en-US")}</dd>
            </div>
            <div data-hot={stage === 0 || undefined}>
              <dt>Rarity of the event</dt>
              <dd>
                {proof.rarityBits} bits <span className="dim">(about 1 in 2^{proof.rarityBits} attempts)</span>
              </dd>
            </div>
            <div data-hot={stage === 1 || undefined} data-hidden={stage < 1 || undefined}>
              <dt>Nonce of the winning attempt</dt>
              <dd>{stage < 1 ? <span className="dim">Shown at the next stage</span> : <Hash value={proof.nonce} kind="hash" head={10} tail={8} />}</dd>
            </div>
            <div data-hot={stage === 1 || undefined} data-hidden={stage < 1 || undefined}>
              <dt>Trace digest in the header</dt>
              <dd>{stage < 1 ? <span className="dim">Shown at the next stage</span> : <Hash value={proof.traceDigest} kind="hash" head={10} tail={8} />}</dd>
            </div>
            <div>
              <dt>Block hash</dt>
              <dd>
                <Hash value={proof.hash} kind="block" head={10} tail={8} />
              </dd>
            </div>
          </dl>

          <ul className="replay-nodes" aria-label="Three independent nodes, illustrated">
            {NODE_NAMES.map((name, n) => {
              const reached = stage > 2 || (stage === 2 && elapsed >= STAGE_MS[2]! - 1);
              const p = stage < 2 ? 0 : stage > 2 ? 1 : nodeProgress(n, elapsed);
              const finished = stage > 2 || p >= 1;
              const w = Math.round(p * 100);
              return (
                <li key={name} data-state={stage < 2 ? "wait" : finished ? "done" : "run"} data-final={reached || undefined}>
                  <p className="node-name">{name}</p>
                  <svg className="node-bar" viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true" focusable="false">
                    <rect className="node-bar-bg" x="0" y="0" width="100" height="6" rx="3" />
                    <rect className="node-bar-fill" x="0" y="0" width={w} height="6" rx="3" />
                  </svg>
                  <p className="node-line">
                    {stage < 2 ? (
                      "Waiting"
                    ) : !finished ? (
                      `Running ${table?.code ?? "the table"}…`
                    ) : stage < 3 ? (
                      <>
                        Digest <code>{truncate(nodeDigest, 6, 6)}</code>
                      </>
                    ) : (
                      <>
                        <code>{truncate(nodeDigest, 6, 6)}</code> matches the header
                      </>
                    )}
                  </p>
                </li>
              );
            })}
          </ul>

          <div className="replay-verdict" data-on={stage >= LAST_STAGE || undefined}>
            {stage >= LAST_STAGE ? <><ProofStatus status="verified" /> <span className="dim">Every node got the same digest.</span></> : <span className="dim">Verdict pending</span>}
          </div>
        </div>
      </div>

      <div className="replay-controls">
        <Button variant="primary" size="md" iconStart={done || stage < 0 ? "refresh" : "arrow-right"} onClick={play} disabled={playing}>
          {reduced ? (done ? "Start again" : "Next stage") : done ? "Replay this proof" : "Play"}
        </Button>
        {reduced ? (
          <Button variant="secondary" size="md" iconStart="arrow-left" onClick={() => setStage((s) => prevStage(s))} disabled={stage <= 0}>
            Previous stage
          </Button>
        ) : null}
        <p className="replay-live" role="status" aria-live="polite">
          Stage {stage + 1} of {STAGES.length}: {here.title}
        </p>
      </div>
      <p className="replay-note">
        Illustration. These are real blocks of a recorded development network, with their real hash, nonce and trace digest. The three nodes show what every full node does; this
        page does not run the simulator, and the live chain is in the explorer.
      </p>
    </div>
  );
}
