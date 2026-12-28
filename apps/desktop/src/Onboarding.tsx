// Onboarding (§17.3): welcome, benchmark, wallet (hybrid by default), pool or solo, summary with the risk notice.
// The wallet's recovery phrase and password are on the dense vault surface.
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { hashrate, short, swnm } from "@swanomaly/ui";
import { Badge, Button, Checkbox, Hash, Icon, Input, Segmented } from "@swanomaly/ui/components";
import { Glyph } from "./glyphs.tsx";
import { Logo } from "@swanomaly/ui/react";
import { type SceneSpec, Stage } from "@swanomaly/ui/stage";

import { type PaymentCost, type Power, type State, commands, message } from "./commands.ts";
import { ErrorNote, Facts, Note, Steps, Vault } from "./ui.tsx";
import { ONBOARDING_STEPS, type Mode, type OnboardingStep, firstStep, modeConfig, modeReady, nextStep, previousStep, skipsWalletStep, stepIndex, walletPanel } from "./onboarding-steps.ts";
import { addressProblem, endpointProblem } from "./network-view.ts";
import { hybridSentence } from "./wallet-view.ts";

type WalletStep =
  | { kind: "choose" }
  | { kind: "write"; phrase: string }
  | { kind: "check"; phrase: string }
  | { kind: "import" }
  | { kind: "password"; phrase: string }
  | { kind: "address"; address: string }
  | { kind: "payout" };

export function Onboarding({ state, onState }: { state: State; onState: (s: State) => void }) {
  const hasWallet = state.wallet.exists || Boolean(state.wallet.payout_only);
  const [step, setStep] = useState<OnboardingStep>(firstStep(hasWallet));
  const [error, setError] = useState<unknown>(null);
  const [bench, setBench] = useState<{ attempts_per_second: number; threads: number; table: string } | null>(null);
  const [mode, setMode] = useState<Mode>(state.config.pool ? "pool" : "solo");
  const [pool, setPool] = useState({ address: state.config.pool ?? "", node: state.config.pool ? state.config.node : "" });
  const run = (p: Promise<unknown>) => p.catch((e: unknown) => setError(message(e)));
  const hasPayout = Boolean(state.wallet.address || state.wallet.payout_only);
  // A computer that already knows the address to pay starts after the wallet step and never goes back to it.
  const [skipWallet] = useState(() => skipsWalletStep(state.wallet));

  const go = (s: OnboardingStep) => {
    setError(null);
    setStep(s);
  };

  return (
    <div className="dk-onb">
      <aside className="dk-onb__art" aria-label="About this step">
      <Stage scene={ONBOARDING_SCENES[step].scene} sceneKey={step} size="full" className="dk-onb__scene" hint={ONBOARDING_SCENES[step].hint}>
        {null}
      </Stage>
      </aside>
      <div className="dk-onb__side">
      <a className="dk-skip" href="#main">
        Skip to content
      </a>
      <header className="dk-onb__top">
        <Logo size="md" label="Miner" />
        <Badge mono>{state.config.network}</Badge>
        <div className="dk-onb__theme">
          <Segmented
            label="Theme"
            size="sm"
            value={state.config.theme}
            options={[
              { value: "ink", label: "Dark", icon: "moon" },
              { value: "paper", label: "Light", icon: "sun" },
            ]}
            onChange={(t) => run(commands.saveConfig({ ...state.config, theme: t as "ink" | "paper" }).then(onState))}
          />
        </div>
      </header>
      <div className="dk-onb__body">
        <aside className="dk-onb__rail" aria-label="Setup progress">
          <Steps steps={ONBOARDING_STEPS} current={stepIndex(step)} label="Setup steps" />
          <p className="dk-onb__rail-note">About three minutes. You can change everything later in Settings.</p>
        </aside>
        <main id="main" className="dk-onb__main">
          {error ? <ErrorNote error={error} /> : null}
          {step === "welcome" ? <Welcome onNext={() => go("benchmark")} /> : null}
          {step === "benchmark" ? (
            <Benchmark
              state={state}
              onState={onState}
              result={bench}
              onResult={setBench}
              onBack={skipWallet ? null : () => go("welcome")}
              onNext={() => go(skipWallet ? "mode" : "wallet")}
            />
          ) : null}
          {step === "wallet" ? <WalletStep state={state} onState={onState} onBack={() => go(previousStep("wallet"))} onNext={() => go("mode")} /> : null}
          {step === "mode" ? (
            <ModeStep
              state={state}
              mode={mode}
              setMode={setMode}
              pool={pool}
              setPool={setPool}
              hasPayout={hasPayout}
              onBack={() => go(skipWallet ? "benchmark" : "wallet")}
              onNext={() =>
                run(commands.saveConfig(modeConfig(state.config, mode, pool)).then((s) => {
                  onState(s);
                  go(nextStep("mode"));
                }))
              }
            />
          ) : null}
          {step === "summary" ? (
            <Summary
              state={state}
              bench={bench}
              mode={mode}
              onOwnNode={(on) => run(commands.saveConfig({ ...state.config, local_node: on }).then(onState))}
              onBack={() => go("mode")}
              onDone={() => run(commands.saveConfig({ ...state.config, onboarded: true }).then(onState))}
            />
          ) : null}
        </main>
      </div>
      </div>
    </div>
  );
}

/** What stands beside each step. The simulations are illustrations. */
const ONBOARDING_SCENES: Record<OnboardingStep, { scene: SceneSpec; hint: string }> = {
  welcome: { scene: { kind: "bell" }, hint: "Most attempts look alike. The rare one far from the rest is the anomaly." },
  benchmark: { scene: { kind: "sim", sim: 0, group: "earth" }, hint: "A tropical cyclone, one of the simulations miners run. Illustration." },
  wallet: { scene: { kind: "seal" }, hint: "A new address joins two signatures: a classical one and a quantum-resistant one." },
  mode: { scene: { kind: "haze" }, hint: "Mine on your own, or share the work and the rewards with others." },
  summary: { scene: { kind: "sim", sim: 0, group: "earth" }, hint: "Every block draws one simulation, and every miner runs that one." },
};

// Every step moves focus to its heading, so keyboard and screen-reader users land on the new content; not the very first one.
let opened = false;

function StepFrame({ title, intro, children, vault }: { title: string; intro?: string; children: ReactNode; vault?: boolean }) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (opened) heading.current?.focus({ preventScroll: true });
    opened = true;
  }, []);
  const body = (
    <>
      <h1 className="dk-onb__title" tabIndex={-1} ref={heading}>
        {title}
      </h1>
      {intro ? <p className="dk-onb__intro">{intro}</p> : null}
      {children}
    </>
  );
  return vault ? (
    <Vault className="dk-onb__card dk-onb__card--vault" label={`${title}, secure area`}>
      {body}
    </Vault>
  ) : (
    <section className="dk-onb__card">{body}</section>
  );
}

function Welcome({ onNext }: { onNext: () => void }) {
  return (
    <StepFrame title="Welcome to Swanomaly" intro="Mining here runs scientific simulations. Each attempt can win a block, blocks and shares pay a wallet, and every block also advances a small AI model that full nodes compute. Setup takes five short steps.">
      <ul className="dk-points">
        <li>
          <Icon name="lock" size={20} />
          <div>
            <h2>Your keys stay on this computer</h2>
            <p>The wallet is encrypted with your password and kept in the system keychain.</p>
          </div>
        </li>
        <li>
          <Icon name="cpu" size={20} />
          <div>
            <h2>You choose how much it uses</h2>
            <p>Pick a power profile, set a temperature limit, and stop or pause at any time.</p>
          </div>
        </li>
        <li>
          <Icon name="shield-check" size={20} />
          <div>
            <h2>Everything is checkable</h2>
            <p>Winning attempts and paid shares are replayed by every full node before they count.</p>
          </div>
        </li>
        <li>
          <Glyph name="ai" size={20} />
          <div>
            <h2>Blocks also train a small AI</h2>
            <p>Each block, yours or not, is one training step for the small AI model of its table. Full nodes compute it, not your miner, and it is scored on records it never trained on. It is a measurement; it never changes what is paid.</p>
          </div>
        </li>
      </ul>
      <div className="dk-onb__actions">
        <Button variant="primary" size="lg" iconEnd="arrow-right" onClick={onNext}>
          Get started
        </Button>
      </div>
    </StepFrame>
  );
}

export function PowerChoice({ value, cores, onChange, label = "Power profile" }: { value: Power; cores: number; onChange: (p: Power) => void; label?: string }) {
  const threads = (p: Power) => Math.max(1, p === "quiet" ? Math.floor(cores / 4) : p === "balanced" ? Math.floor(cores / 2) : cores);
  const hints: Record<Power, string> = { quiet: "Light and cool. Fine to leave running while you work.", balanced: "A good default for a computer you also use.", max: "Every core. Warmer and louder; best for a dedicated machine." };
  return (
    <div role="radiogroup" aria-label={label} className="dk-power">
      {(["quiet", "balanced", "max"] as const).map((p) => (
        <button key={p} type="button" role="radio" aria-checked={value === p} aria-label={`${p} profile: ${threads(p)} of ${cores} cores`} onClick={() => onChange(p)} className="dk-power__item">
          <span className="dk-power__name">{p}</span>
          <span className="dk-power__threads">
            {threads(p)} of {cores} cores
          </span>
          <span className="dk-power__hint">{hints[p]}</span>
        </button>
      ))}
    </div>
  );
}

function useElapsed(running: boolean): number {
  const [s, setS] = useState(0);
  useEffect(() => {
    if (!running) {
      setS(0);
      return;
    }
    const t0 = Date.now();
    const id = window.setInterval(() => setS(Math.floor((Date.now() - t0) / 1000)), 500);
    return () => window.clearInterval(id);
  }, [running]);
  return s;
}

function Benchmark({ state, onState, result, onResult, onBack, onNext }: { state: State; onState: (s: State) => void; result: { attempts_per_second: number; threads: number; table: string } | null; onResult: (r: { attempts_per_second: number; threads: number; table: string }) => void; onBack: (() => void) | null; onNext: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const elapsed = useElapsed(busy);
  const pct = Math.min(100, Math.round((elapsed / 60) * 100));
  return (
    <StepFrame title="Benchmark">
      <p className="dk-onb__intro">Sixty seconds of real attempts on the built-in reference engine, to show what this computer ({state.cores} cores) does with the chosen power profile. It measures the processor; the engine for each launch table is picked later, when mining starts.</p>
      <h2 className="dk-onb__sub">Power profile</h2>
      <PowerChoice value={state.config.power} cores={state.cores} onChange={(power) => void commands.saveConfig({ ...state.config, power }).then(onState)} />
      {busy ? (
        <div className="dk-progress" role="status">
          <div className="dk-progress__bar" aria-hidden="true">
            <span style={{ inlineSize: `${pct}%` }} />
          </div>
          <p>Running for 60 seconds… {Math.min(60, elapsed)} s so far. Your computer works at full tilt, so fans may spin up.</p>
        </div>
      ) : null}
      {result ? (
        <p className="dk-onb__result tabular" data-testid="benchmark" role="status">
          {hashrate(result.attempts_per_second)} on the reference engine ({result.threads} threads)
        </p>
      ) : null}
      {error ? <ErrorNote error={error} /> : null}
      <div className="dk-onb__actions">
        {onBack ? (
          <Button variant="ghost" disabled={busy} onClick={onBack}>
            Back
          </Button>
        ) : null}
        <Button
          variant={result ? "secondary" : "primary"}
          loading={busy}
          onClick={() => {
            setBusy(true);
            setError(null);
            commands
              .benchmark(60)
              .then(onResult)
              .catch((e: unknown) => setError(message(e)))
              .finally(() => setBusy(false));
          }}
        >
          {busy ? "Running for 60 seconds…" : result ? "Run again" : "Run the benchmark"}
        </Button>
        <Button variant={result ? "primary" : "secondary"} disabled={busy} onClick={onNext}>
          {result ? "Continue" : "Skip"}
        </Button>
      </div>
    </StepFrame>
  );
}

// ---- Wallet ----------------------------------------------------------------------------------------------------------

function WalletStep({ state, onState, onBack, onNext }: { state: State; onState: (s: State) => void; onBack: () => void; onNext: () => void }) {
  const [w, setW] = useState<WalletStep>({ kind: "choose" });
  const [error, setError] = useState<unknown>(null);
  const run = (p: Promise<unknown>) => p.catch((e: unknown) => setError(message(e)));
  const fail = (e: unknown) => setError(message(e));
  const panel = walletPanel(state.wallet);
  return (
    <>
      {error ? <ErrorNote error={error} /> : null}
      {w.kind === "choose" && panel === "unlock" ? (
        <UnlockStored
          onBack={onBack}
          onUnlock={(password) => {
            setError(null);
            return run(
              commands.unlock(password).then((s) => {
                onState(s);
                onNext();
              }),
            );
          }}
        />
      ) : null}
      {w.kind === "choose" && panel === "stored" ? (
        <StepFrame title="Wallet" intro="This computer already holds a wallet. Blocks and shares pay its address.">
          <p className="dk-address__value">{state.wallet.address}</p>
          <div className="dk-onb__actions">
            <Button variant="ghost" onClick={onBack}>
              Back
            </Button>
            <Button variant="primary" onClick={onNext}>
              Continue
            </Button>
          </div>
        </StepFrame>
      ) : null}
      {w.kind === "choose" && panel === "choose" ? (
        <StepFrame title="Wallet" intro="Blocks and shares pay a wallet. A new wallet gets a hybrid (quantum-resistant) address; a classical address stays available in the wallet's Advanced section.">
          <div className="dk-choices">
            <button type="button" className="dk-choice" data-primary="" onClick={() => run(commands.newPhrase().then((r) => setW({ kind: "write", phrase: r.phrase })))}>
              <Icon name="plus" size={20} />
              <span className="dk-choice__title">Create a wallet</span>
              <span className="dk-choice__text">Recommended. You get 24 words to write down, then a hybrid address.</span>
            </button>
            <button type="button" className="dk-choice" onClick={() => setW({ kind: "import" })}>
              <Icon name="download" size={20} />
              <span className="dk-choice__title">Import a recovery phrase</span>
              <span className="dk-choice__text">Use a wallet you already have. Its 24 words give the same addresses here.</span>
            </button>
            <button type="button" className="dk-choice" onClick={() => setW({ kind: "payout" })}>
              <Icon name="link" size={20} />
              <span className="dk-choice__title">Payout address only</span>
              <span className="dk-choice__text">For pools: no keys are kept on this computer, rewards go to an address you enter.</span>
            </button>
          </div>
          <div className="dk-onb__actions">
            <Button variant="ghost" onClick={onBack}>
              Back
            </Button>
          </div>
        </StepFrame>
      ) : null}
      {w.kind === "write" ? <WritePhrase phrase={w.phrase} onNext={() => setW({ kind: "check", phrase: w.phrase })} onBack={() => setW({ kind: "choose" })} /> : null}
      {w.kind === "check" ? <CheckPhrase phrase={w.phrase} onBack={() => setW({ kind: "write", phrase: w.phrase })} onNext={() => setW({ kind: "password", phrase: w.phrase })} /> : null}
      {w.kind === "import" ? <ImportPhrase onBack={() => setW({ kind: "choose" })} onNext={(phrase) => setW({ kind: "password", phrase })} /> : null}
      {w.kind === "password" ? (
        <Protect
          onDone={(password) =>
            commands.storeWallet(w.phrase, password).then((s) => {
              onState(s);
              setW(s.wallet.address ? { kind: "address", address: s.wallet.address } : { kind: "choose" });
            })
          }
        />
      ) : null}
      {w.kind === "address" ? <YourAddress address={w.address} network={state.config.network} onNext={onNext} /> : null}
      {w.kind === "payout" ? (
        <PayoutOnly
          network={state.config.network}
          onBack={() => setW({ kind: "choose" })}
          onDone={(address) =>
            commands.payoutOnly(address).then((s) => {
              onState(s);
              onNext();
            })
          }
          onError={fail}
        />
      ) : null}
    </>
  );
}

/** A stored wallet whose address the settings no longer know: only its password, nothing that could replace the phrase. */
function UnlockStored({ onBack, onUnlock }: { onBack: () => void; onUnlock: (password: string) => Promise<unknown> }) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <StepFrame vault title="Unlock your wallet" intro="This computer already holds a wallet, but the settings no longer say its address. Unlock it with its password: the same wallet and the same address come back.">
      <form
        className="dk-form"
        onSubmit={(e) => {
          e.preventDefault();
          setBusy(true);
          onUnlock(password).finally(() => setBusy(false));
        }}
      >
        <Input label="Password" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
        <div className="dk-onb__actions">
          <Button variant="ghost" type="button" onClick={onBack}>
            Back
          </Button>
          <Button type="submit" variant="primary" loading={busy} disabled={!password}>
            {busy ? "Unlocking…" : "Unlock"}
          </Button>
        </div>
      </form>
    </StepFrame>
  );
}

function PhraseGrid({ phrase, label }: { phrase: string; label: string }) {
  return (
    <ol className="dk-words" aria-label={label}>
      {phrase.split(" ").map((w, i) => (
        <li key={i}>
          <span className="dk-words__n">{i + 1}</span>
          <span className="dk-words__w">{w}</span>
        </li>
      ))}
    </ol>
  );
}

function WritePhrase({ phrase, onNext, onBack }: { phrase: string; onNext: () => void; onBack: () => void }) {
  const [saved, setSaved] = useState(false);
  return (
    <StepFrame vault title="Write down your recovery phrase" intro="On paper, in this order. It is shown once and is the only way to recover the wallet.">
      <PhraseGrid phrase={phrase} label="Recovery phrase" />
      <Note icon="alert" tone="warning">
        Anyone who has these words can spend your funds. Never type them into a website, and never share them.
      </Note>
      <Checkbox label="I wrote the 24 words down" checked={saved} onChange={(e) => setSaved(e.target.checked)} />
      <div className="dk-onb__actions">
        <Button variant="ghost" onClick={onBack}>
          Back
        </Button>
        <Button variant="primary" disabled={!saved} onClick={onNext}>
          Continue
        </Button>
      </div>
    </StepFrame>
  );
}

function CheckPhrase({ phrase, onBack, onNext }: { phrase: string; onBack: () => void; onNext: () => void }) {
  const words = phrase.split(" ");
  const asked = useMemo(() => {
    const picks = new Set<number>();
    for (const x of crypto.getRandomValues(new Uint32Array(16))) if (picks.size < 3) picks.add(x % 24);
    return [...picks].sort((a, b) => a - b);
  }, []);
  const [answers, setAnswers] = useState<Record<number, string>>({});
  const ok = asked.every((i) => (answers[i] ?? "").trim().toLowerCase() === words[i]);
  return (
    <StepFrame vault title="Check your recovery phrase" intro="Type three of the words, to be sure you wrote them down correctly.">
      <div className="dk-check">
        {asked.map((i) => (
          <Input key={i} label={`Word ${i + 1}`} autoComplete="off" spellCheck={false} value={answers[i] ?? ""} onChange={(e) => setAnswers({ ...answers, [i]: e.target.value })} />
        ))}
      </div>
      <div className="dk-onb__actions">
        <Button variant="ghost" onClick={onBack}>
          Back
        </Button>
        <Button variant="primary" disabled={!ok} onClick={onNext}>
          Continue
        </Button>
      </div>
    </StepFrame>
  );
}

function ImportPhrase({ onBack, onNext }: { onBack: () => void; onNext: (phrase: string) => void }) {
  const [text, setText] = useState("");
  const count = text.trim() ? text.trim().split(/\s+/).length : 0;
  return (
    <StepFrame vault title="Import a recovery phrase" intro="Type or paste the 24 words of your wallet, separated by spaces. They are checked when you choose the password.">
      <div className="swn-field">
        <label className="swn-label" htmlFor="dk-import">
          24 words, separated by spaces
        </label>
        <textarea id="dk-import" className="dk-textarea" autoComplete="off" spellCheck={false} value={text} onChange={(e) => setText(e.target.value)} rows={4} aria-describedby="dk-import-count" />
        <p className="swn-hint" id="dk-import-count">
          {count} of 24 words
        </p>
      </div>
      <div className="dk-onb__actions">
        <Button variant="ghost" onClick={onBack}>
          Back
        </Button>
        <Button variant="primary" disabled={count !== 24} onClick={() => onNext(text)}>
          Continue
        </Button>
      </div>
    </StepFrame>
  );
}

function Protect({ onDone }: { onDone: (password: string) => Promise<unknown> }) {
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const tooShort = password.length > 0 && password.length < 12;
  return (
    <StepFrame vault title="Protect the wallet" intro="The recovery phrase is encrypted with this password and kept in the system keychain.">
      <form
        className="dk-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (password.length < 12) return setError("Use at least 12 characters.");
          if (password !== confirm) return setError("The two passwords differ.");
          setBusy(true);
          setError(null);
          onDone(password).catch((err: unknown) => {
            setError(message(err));
            setBusy(false);
          });
        }}
      >
        <Input label="Password" hint="At least 12 characters." type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} error={tooShort ? "Use at least 12 characters." : undefined} />
        <Input label="Password again" type="password" autoComplete="new-password" value={confirm} onChange={(e) => setConfirm(e.target.value)} error={error ?? undefined} />
        <div className="dk-onb__actions">
          <Button type="submit" variant="primary" loading={busy}>
            {busy ? "Encrypting…" : "Save the wallet"}
          </Button>
        </div>
      </form>
    </StepFrame>
  );
}

/** The address of the new wallet: the hybrid one, with the one plain sentence about what it is and what it costs. */
function YourAddress({ address, network, onNext }: { address: string; network: string; onNext: () => void }) {
  const [cost, setCost] = useState<PaymentCost | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    commands.cost().then((c) => setCost(c.hybrid)).catch((e: unknown) => setError(message(e)));
  }, []);
  return (
    <StepFrame vault title="Your address">
      <div className="dk-address">
        <Badge tone="success" icon="shield-check">
          Hybrid address
        </Badge>
        <p className="dk-address__value" data-testid="your-address">
          {address}
        </p>
        <Hash value={address} kind="address" full={false} />
      </div>
      <p className="dk-onb__intro">This is your hybrid address. Mining rewards and payments go here, and you share it to get paid. Only send {network} SWNM to it.</p>
      {cost ? (
        <p className="dk-onb__intro" data-testid="hybrid-sentence">
          {hybridSentence(cost, swnm(cost.fee))}
        </p>
      ) : null}
      <p className="dk-onb__fine">The same recovery phrase also gives a classical address, kept in the wallet's Advanced section.</p>
      {error ? <ErrorNote error={error} /> : null}
      <div className="dk-onb__actions">
        <Button variant="primary" onClick={onNext}>
          Continue
        </Button>
      </div>
    </StepFrame>
  );
}

function PayoutOnly({ network, onBack, onDone, onError }: { network: string; onBack: () => void; onDone: (a: string) => Promise<unknown>; onError: (e: unknown) => void }) {
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);
  const problem = addressProblem(address, network);
  return (
    <StepFrame title="Payout address only" intro="For pools: blocks and shares pay this address. No keys are kept on this computer. Both kinds of address are accepted: a hybrid (quantum-resistant) address, which new wallets create by default, or a classical one.">
      <Input label={`A ${network} address`} mono value={address} onChange={(e) => setAddress(e.target.value)} error={problem ?? undefined} hint="The checksum is checked when you continue." />
      <div className="dk-onb__actions">
        <Button variant="ghost" onClick={onBack}>
          Back
        </Button>
        <Button
          variant="primary"
          loading={busy}
          disabled={!address.trim() || problem !== null}
          onClick={() => {
            setBusy(true);
            onDone(address).catch(onError).finally(() => setBusy(false));
          }}
        >
          Continue
        </Button>
      </div>
    </StepFrame>
  );
}

// ---- Pool or solo -----------------------------------------------------------------------------------------------------

function ModeStep({ state, mode, setMode, pool, setPool, hasPayout, onBack, onNext }: { state: State; mode: Mode; setMode: (m: Mode) => void; pool: { address: string; node: string }; setPool: (p: { address: string; node: string }) => void; hasPayout: boolean; onBack: () => void; onNext: () => void }) {
  const nodeProblem = mode === "pool" && pool.node ? endpointProblem(pool.node, "pool endpoint") : null;
  const addrProblem = mode === "pool" ? addressProblem(pool.address, state.config.network) : null;
  const ready = modeReady(mode, { hasPayout, poolAddress: pool.address, poolNode: pool.node }) && !nodeProblem && !addrProblem;
  return (
    <StepFrame title="Pool or solo" intro="Choose how your computer is rewarded. You can switch later in Network and pool.">
      <div role="radiogroup" aria-label="Mining mode" className="dk-choices dk-choices--two">
        <button type="button" role="radio" aria-checked={mode === "solo"} className="dk-choice" onClick={() => setMode("solo")}>
          <Icon name="cube" size={20} />
          <span className="dk-choice__title">Solo</span>
          <span className="dk-choice__text">You mine on your own. When your computer finds a block, the reward is paid straight to your address. Blocks are rare; paid shares come more often.</span>
        </button>
        <button type="button" role="radio" aria-checked={mode === "pool"} className="dk-choice" onClick={() => setMode("pool")}>
          <Icon name="layers" size={20} />
          <span className="dk-choice__title">Pool</span>
          <span className="dk-choice__text">You mine together with others. The pool collects the rewards and pays your part to your address.</span>
        </button>
      </div>
      {mode === "pool" ? (
        <div className="dk-form">
          <Input label="Pool address" mono value={pool.address} onChange={(e) => setPool({ ...pool, address: e.target.value })} error={addrProblem ?? undefined} hint={`The address the pool is paid on. It starts with the ${state.config.network} prefix.`} />
          <Input label="Pool endpoint" mono value={pool.node} onChange={(e) => setPool({ ...pool, node: e.target.value })} error={nodeProblem ?? undefined} hint="Where your computer connects, for example https://pool.example.org:28556. Your pool operator gives you both." />
        </div>
      ) : null}
      {!hasPayout ? <Note icon="alert" tone="warning">There is no wallet or payout address on this computer yet. Go back and create a wallet first.</Note> : null}
      <div className="dk-onb__actions">
        <Button variant="ghost" onClick={onBack}>
          Back
        </Button>
        <Button variant="primary" disabled={!ready} onClick={onNext}>
          Continue
        </Button>
      </div>
    </StepFrame>
  );
}

// ---- Summary ----------------------------------------------------------------------------------------------------------

function Summary({ state, bench, mode, onOwnNode, onBack, onDone }: { state: State; bench: { attempts_per_second: number; threads: number; table: string } | null; mode: Mode; onOwnNode: (on: boolean) => void; onBack: () => void; onDone: () => void }) {
  const [read, setRead] = useState(false);
  const c = state.config;
  const address = state.wallet.address ?? state.wallet.payout_only;
  const threads = Math.max(1, c.power === "quiet" ? Math.floor(state.cores / 4) : c.power === "balanced" ? Math.floor(state.cores / 2) : state.cores);
  return (
    <StepFrame title="Summary" intro="Check the setup, read the notice, and start.">
      <Facts
        rows={[
          { label: "Network", value: c.network },
          { label: "Mining", value: mode === "pool" ? "For a pool" : "Solo" },
          { label: "Rewards go to", value: address ? short(address, 10) : "Not set", mono: true },
          { label: "Power profile", value: `${c.power}, ${threads} of ${state.cores} cores` },
          { label: "Benchmark", value: bench ? `${hashrate(bench.attempts_per_second)} on the reference engine` : c.benchmark ? `${hashrate(c.benchmark)} (earlier run)` : "Not run" },
        ]}
      />
      {mode === "solo" && state.own_node_available ? (
        <div className="dk-notice">
          <h2>A node on this computer</h2>
          <p>It downloads the chain and checks every block itself. While it catches up, or if it stops, mining goes through a public node. It uses disk space, memory and your internet connection. You can change this later in Network and pool.</p>
          <Checkbox label="Run a node on this computer" checked={c.local_node} onChange={(e) => onOwnNode(e.target.checked)} />
        </div>
      ) : null}
      <div className="dk-notice">
        <h2>Terms and risk notice</h2>
        <p>
          The terms of use and the miner licence{state.config.network === "testnet" ? ", and the testnet rules," : ""} are published on the Swanomaly website. Read them before you mine. Mining uses electricity and wears hardware; rewards are not guaranteed.
        </p>
      </div>
      <Checkbox label="I have read the notice" checked={read} onChange={(e) => setRead(e.target.checked)} />
      <div className="dk-onb__actions">
        <Button variant="ghost" onClick={onBack}>
          Back
        </Button>
        <Button variant="primary" size="lg" disabled={!read} onClick={onDone}>
          Start using Swanomaly
        </Button>
      </div>
    </StepFrame>
  );
}
