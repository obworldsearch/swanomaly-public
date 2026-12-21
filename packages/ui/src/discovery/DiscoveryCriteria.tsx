"use client";
// The four proofs and the signature, as a sequence a visitor can walk and try. Pressing "Mark as met" on each proof shows the one
// thing the page has to teach: a candidate becomes a discovery only when all four proofs are on record AND the founder signs.
// It is an illustration and says so; nothing here reads or writes real records.
//
// No script (or before it runs): every step is simply printed, one after the other. With script, one panel shows at a time. Reduced
// motion: the same, without the fill and the pulse.
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";

import { Button } from "../components/Button.tsx";
import { Icon } from "../components/icons.tsx";
import { CRITERIA, SIGNATURE_STEP } from "./content.ts";
import { verdict } from "./logic.ts";

const STEPS = [...CRITERIA.map((c) => ({ id: c.key, letter: c.letter as string, name: c.name, plain: c.plain, needs: c.needs, never: c.never })), { id: "signature", letter: "\u2713", ...SIGNATURE_STEP }];

export function DiscoveryCriteria() {
  const uid = useId();
  const [ready, setReady] = useState(false);
  const [step, setStep] = useState(0);
  const [met, setMet] = useState<boolean[]>([false, false, false, false]);
  const [signed, setSigned] = useState(false);
  const tabs = useRef<Array<HTMLButtonElement | null>>([]);
  useEffect(() => setReady(true), []);

  const all = met.every(Boolean);
  const v = verdict(met, signed && all);
  const toggle = (i: number) => {
    setMet((m) => m.map((x, k) => (k === i ? !x : x)));
    // A proof taken back withdraws the signature: it covered the evidence.
    setSigned(false);
  };
  const onKey = (e: KeyboardEvent<HTMLButtonElement>, i: number) => {
    const to = e.key === "ArrowRight" || e.key === "ArrowDown" ? (i + 1) % STEPS.length : e.key === "ArrowLeft" || e.key === "ArrowUp" ? (i + STEPS.length - 1) % STEPS.length : e.key === "Home" ? 0 : e.key === "End" ? STEPS.length - 1 : -1;
    if (to < 0) return;
    e.preventDefault();
    setStep(to);
    tabs.current[to]?.focus();
  };
  const reset = () => {
    setMet([false, false, false, false]);
    setSigned(false);
    setStep(0);
  };

  return (
    <div className="dsc-seq" data-ready={ready || undefined} data-verdict={v.tone}>
      <div className="dsc-seq__rail" role="tablist" aria-label="The four proofs and the signature">
        {STEPS.map((s, i) => {
          const done = i < 4 ? met[i] : signed && all;
          return (
            <button
              key={s.id}
              ref={(el) => {
                tabs.current[i] = el;
              }}
              type="button"
              role="tab"
              id={`${uid}-t${i}`}
              aria-selected={step === i}
              aria-controls={`${uid}-p${i}`}
              tabIndex={step === i ? 0 : -1}
              className="dsc-node"
              data-done={done || undefined}
              data-last={i === 4 || undefined}
              onClick={() => setStep(i)}
              onKeyDown={(e) => onKey(e, i)}
            >
              <span className="dsc-node__dot" aria-hidden="true">
                {done ? <Icon name="check" size={16} /> : s.letter}
              </span>
              <span className="dsc-node__name">{s.name}</span>
              <span className="dsc-node__state">{done ? (i < 4 ? "On record" : "Signed") : i < 4 ? "Not on record" : "Not signed"}</span>
            </button>
          );
        })}
      </div>

      <div className="dsc-seq__panels">
        {STEPS.map((s, i) => (
          <section key={s.id} role="tabpanel" id={`${uid}-p${i}`} aria-labelledby={`${uid}-t${i}`} className="dsc-pane" hidden={ready && step !== i} tabIndex={0}>
            <p className="dsc-eyebrow">{i < 4 ? `Proof ${s.letter}` : "The last step"}</p>
            <h3 className="dsc-h3">{s.name}</h3>
            <p className="dsc-pane__plain">{s.plain}</p>
            <div className="dsc-pane__cols">
              <div>
                <p className="dsc-label">What must exist</p>
                <ul className="dsc-list">
                  {s.needs.map((n) => (
                    <li key={n}>{n}</li>
                  ))}
                </ul>
              </div>
              <div>
                <p className="dsc-label">What it never means</p>
                <p className="dsc-pane__never">{s.never}</p>
              </div>
            </div>
            {ready ? (
              <div className="dsc-pane__try">
                {i < 4 ? (
                  <Button variant="secondary" aria-pressed={met[i]} onClick={() => toggle(i)}>
                    {met[i] ? "Take this proof back" : "Mark this proof as met"}
                  </Button>
                ) : (
                  <Button variant="secondary" aria-pressed={signed && all} disabled={!all} onClick={() => setSigned((x) => !x)}>
                    {signed && all ? "Withdraw the signature" : "Sign as the founder"}
                  </Button>
                )}
                {i === 4 && !all ? <span className="dsc-hint">Locked: it needs all four proofs.</span> : null}
              </div>
            ) : null}
          </section>
        ))}
      </div>

      {ready ? (
        <div className="dsc-verdict" data-tone={v.tone}>
          <div className="dsc-verdict__main" role="status" aria-live="polite">
            <p className="dsc-verdict__title">{v.title}</p>
            <p className="dsc-verdict__note">{v.note}</p>
          </div>
          <Button variant="ghost" onClick={reset}>
            Start again
          </Button>
        </div>
      ) : null}
      <p className="dsc-fine">
        {ready ? "Try it: mark each proof as met and watch when a candidate becomes a discovery. " : ""}This is an illustration; no real record is read or changed.
      </p>
    </div>
  );
}
