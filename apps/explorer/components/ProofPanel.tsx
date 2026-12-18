"use client";
// The proof panel of a block: the winning attempt (table, version, nonce, trace digest), the replayed paid shares, and six
// steps that assemble one after the other the first time the panel is seen. The browser fetches the block's bytes from the
// public API itself and re-computes the checks with lib/verify.ts (the same code as the terminal's `verify`); nothing here
// is taken from what the page rendered. Static under reduced motion. The replay of the attempt belongs to the nodes: the
// panel says so instead of claiming it.
import Link from "next/link";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { createClient } from "@swanomaly/sdk";
import { Badge, Banner, Button, Hash, Icon, ProofStatus, type ProofState } from "@swanomaly/ui/components";

import { overall, proofSteps, type ProofStep } from "@/lib/proof";
import { reducedMotion } from "@/lib/now";
import { type Verdict, verifyBlock } from "@/lib/verify";

type Fetch = "idle" | "loading" | "ready" | "missing" | "error";

export interface ProofPanelProps {
  apiBase: string;
  height: number;
  hash: string;
  prevHash: string;
  nonce: string | null;
  traceDigest: string | null;
  table: { id: number; code: string | null; name: string | null; version: number; fam: string };
  shares: { position: number; miner: string }[];
}

const STAGGER = 240;
const SETTLE = 380;
const SHOWN_SHARES = 12;

const LABEL: Record<ProofState, string> = { verified: "Verified here", replayed: "Replayed by nodes", pending: "Not checked yet", rejected: "Does not match", stale: "Stale" };

export function ProofPanel({ apiBase, height, hash, prevHash, nonce, traceDigest, table, shares }: ProofPanelProps) {
  const genesis = height === 0;
  const root = useRef<HTMLElement>(null);
  const [fetchState, setFetch] = useState<Fetch>("idle");
  const [verdict, setVerdict] = useState<Verdict | null>(null);
  const [shown, setShown] = useState(0);
  const [settled, setSettled] = useState(0);
  const [flare, setFlare] = useState(false);
  const started = useRef(false);
  const timers = useRef<ReturnType<typeof setInterval> | null>(null);

  const steps = useMemo(() => proofSteps(verdict, { genesis }), [verdict, genesis]);
  const n = steps.length;
  const finished = settled >= n;
  const headline = finished ? overall(steps) : "pending";

  const run = useCallback(async () => {
    const reduce = reducedMotion();
    if (timers.current) clearInterval(timers.current);
    setFetch("loading");
    setVerdict(null);
    setFlare(false);
    if (reduce) {
      setShown(n);
      setSettled(0);
    } else {
      setShown(0);
      setSettled(0);
      let i = 0;
      timers.current = setInterval(() => {
        i += 1;
        setShown(i);
        if (i >= n && timers.current) clearInterval(timers.current);
      }, STAGGER);
    }
    try {
      const client = createClient({ baseUrl: apiBase });
      const from = Math.max(0, height - 1);
      const proofs = await client.proofs(from, height - from + 1);
      const target = proofs.find((p) => p.height === height && p.hash === hash);
      if (!target) {
        setFetch("missing");
        return;
      }
      const parent = proofs.find((p) => p.height === height - 1);
      setVerdict(verifyBlock(target, parent ? verifyBlock(parent, null).hash : null));
      setFetch("ready");
    } catch {
      setFetch("error");
    }
  }, [apiBase, hash, height, n]);

  // The first time the panel is seen: fetch, then assemble and settle step by step.
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const go = () => {
      if (started.current) return;
      started.current = true;
      void run();
    };
    if (typeof IntersectionObserver === "undefined") {
      go();
      return;
    }
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          io.disconnect();
          go();
        }
      },
      { threshold: 0.15 },
    );
    io.observe(el);
    return () => {
      io.disconnect();
      if (timers.current) clearInterval(timers.current);
    };
  }, [run]);

  // Settling: a step resolves a moment after it appears, once the answer is in.
  const answered = fetchState === "ready" || fetchState === "missing" || fetchState === "error";
  useEffect(() => {
    if (!answered) return;
    if (settled >= shown) return;
    const t = setTimeout(() => setSettled((s) => Math.min(s + 1, shown)), reducedMotion() ? 0 : SETTLE);
    return () => clearTimeout(t);
  }, [answered, shown, settled]);
  useEffect(() => {
    if (finished && fetchState === "ready" && overall(steps) === "verified" && !reducedMotion()) {
      setFlare(true);
      const t = setTimeout(() => setFlare(false), 1600);
      return () => clearTimeout(t);
    }
  }, [finished, fetchState, steps]);

  const phase = (i: number) => (i >= shown ? "wait" : i >= settled ? "work" : "done");
  const running = fetchState === "loading" || (answered && !finished);
  const headLabel =
    fetchState === "error" ? "Could not check" : fetchState === "missing" ? "No proof data" : headline === "verified" ? "Verified in your browser" : headline === "rejected" ? "A check failed" : running ? "Checking in your browser" : "Not checked yet";

  return (
    <section ref={root} id="proof" className="card ex-proof" aria-labelledby="proof-h" data-flare={flare || undefined} data-status={headline}>
      <div className="card-head">
        <div>
          <p className="t-eyebrow">Proof</p>
          <h2 id="proof-h" className="t-title">
            The winning attempt
          </h2>
        </div>
        <ProofStatus status={headline} label={headLabel} className="ex-proof__badge" aria-live="polite" />
      </div>

      <div className="ex-proof__grid">
        <div className="ex-proof__attempt">
          <h3 className="t-h3">Attempt</h3>
          <dl className="facts">
            <div>
              <dt>Table</dt>
              <dd>
                <span className={`fchip ${table.fam}`}>
                  {table.code ? <code>{table.code}</code> : <code>#{table.id}</code>}
                  {table.name ? <span>{table.name}</span> : null}
                </span>{" "}
                <span className="t-muted">· version {table.version}</span>
              </dd>
            </div>
            <div>
              <dt>Block hash</dt>
              <dd>
                <Hash value={hash} kind="block" full />
              </dd>
            </div>
            <div>
              <dt>Nonce</dt>
              <dd>{genesis || !nonce ? <span className="t-muted">None: the genesis block is not mined</span> : <Hash value={nonce} kind="hash" full />}</dd>
            </div>
            <div>
              <dt>Trace digest</dt>
              <dd>{genesis || !traceDigest ? <span className="t-muted">None: the genesis block is not mined</span> : <Hash value={traceDigest} kind="hash" full />}</dd>
            </div>
            <div>
              <dt>Parent</dt>
              <dd>
                {genesis ? <span className="t-muted">None: this is the first block</span> : <Hash value={prevHash} kind="block" href={`/block/${height - 1}`} full />}
              </dd>
            </div>
          </dl>
          {genesis ? null : (
            <p className="card-note">
              To replay the attempt yourself, take the block&apos;s template (the header without its last 64 bytes) and the nonce, run the table&apos;s reference simulator on them, and the trace digest comes out again.
            </p>
          )}
        </div>

        <div className="ex-proof__steps">
          <h3 className="t-h3">Checks</h3>
          <ol className="ex-steps" aria-label="Verification steps">
            {steps.map((s, i) => (
              <Step key={s.id} step={s} index={i} phase={phase(i)} loading={fetchState === "loading"} />
            ))}
          </ol>
        </div>
      </div>

      <div className="ex-proof__shares">
        <h3 className="t-h3">Paid shares replayed ({shares.length})</h3>
        {shares.length === 0 ? (
          <p className="card-note">This block pays no share round.</p>
        ) : (
          <>
            <p className="card-note">
              Each share is a smaller proof of the same kind: its own template, nonce and trace digest. The &ldquo;Paid shares&rdquo; check above re-computes every one of them.
            </p>
            <ul className="ex-shares" role="list">
              {shares.slice(0, SHOWN_SHARES).map((s) => (
                <li key={s.position}>
                  <span className="ex-shares__n">#{s.position + 1}</span>
                  <Hash value={s.miner} kind="address" href={`/address/${s.miner}`} head={10} tail={6} />
                </li>
              ))}
            </ul>
            {shares.length > SHOWN_SHARES ? (
              <details className="ex-more">
                <summary>Show the other {shares.length - SHOWN_SHARES} shares</summary>
                <ul className="ex-shares" role="list">
                  {shares.slice(SHOWN_SHARES).map((s) => (
                    <li key={s.position}>
                      <span className="ex-shares__n">#{s.position + 1}</span>
                      <Hash value={s.miner} kind="address" href={`/address/${s.miner}`} head={10} tail={6} />
                    </li>
                  ))}
                </ul>
              </details>
            ) : null}
          </>
        )}
      </div>

      {fetchState === "error" || fetchState === "missing" ? (
        <Banner
          tone="warning"
          title={fetchState === "error" ? "The block's bytes could not be fetched" : "The API has no proof data for this block"}
          action={
            <Button variant="secondary" size="sm" onClick={() => void run()}>
              Try again
            </Button>
          }
        >
          {fetchState === "error" ? "Your browser could not reach the public API. Nothing was checked, so nothing is shown as verified." : "Proof data is kept for recent blocks. Nothing was checked, so nothing is shown as verified."}
        </Banner>
      ) : null}

      <footer className="ex-proof__foot">
        <div>
          <p className="ex-proof__foot-title">
            <Icon name="shield-check" size={20} /> Verify it yourself
          </p>
          <p className="card-note">
            Your browser fetched the block&apos;s bytes from the public API and re-computed these checks. The data comes from the same server as the rest of the explorer, so the checks show that it is consistent, not that the server is honest: replay the attempt to be sure.
          </p>
        </div>
        <div className="ex-actions-row">
          <Button variant="secondary" size="md" iconStart="refresh" loading={fetchState === "loading"} onClick={() => void run()}>
            Run the checks again
          </Button>
          <Link href={`/terminal?run=${encodeURIComponent(`verify ${height}`)}`} className="swn-btn" data-variant="ghost" data-size="md">
            <span className="swn-btn__label">Open in terminal</span>
          </Link>
        </div>
      </footer>
    </section>
  );
}

const MARK: Record<ProofStep["state"], "check" | "x" | "refresh" | "clock" | "dash-circle"> = {
  verified: "check",
  rejected: "x",
  replayed: "refresh",
  pending: "clock",
  skipped: "dash-circle",
};

function Step({ step, index, phase, loading }: { step: ProofStep; index: number; phase: "wait" | "work" | "done"; loading: boolean }) {
  const state: ProofStep["state"] = phase === "done" ? step.state : "pending";
  return (
    <li className="ex-step" data-phase={phase} data-state={state}>
      <span className="ex-step__marker" aria-hidden="true">
        {state === "pending" && phase !== "wait" && loading ? <Icon name="loader" size={16} className="swn-spin" /> : phase === "wait" ? <span>{index + 1}</span> : <Icon name={MARK[state]} size={16} />}
      </span>
      <div className="ex-step__body">
        <div className="ex-step__head">
          <h4 className="ex-step__title">{step.title}</h4>
          {state === "skipped" ? <Badge tone="neutral">Not applicable</Badge> : <ProofStatus status={state} size="sm" label={state === "pending" && phase === "work" ? "Checking" : LABEL[state]} />}
        </div>
        <p className="ex-step__q">{step.question}</p>
        {phase === "done" && step.detail ? <p className="ex-step__detail">{step.detail}</p> : null}
      </div>
    </li>
  );
}
