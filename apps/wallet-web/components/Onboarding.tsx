"use client";
// Create or restore a wallet (§17.2, §17.3): the recovery phrase with its safety copy, a check of three words, then how the
// phrase is encrypted in this browser (a passkey, or a password).
import { type ReactNode, useEffect, useMemo, useState } from "react";

import { Banner, Button, Checkbox, Icon, Input, type IconName } from "@swanomaly/ui/components";
import { type Network, type VaultRecord, isRecoveryPhrase, lockWithPasskey, lockWithPassword, newPrfSalt, newRecoveryPhrase } from "@swanomaly/wallet";

import { addressPrefix, networkLabel, passwordStrength } from "../lib/network.ts";
import { createPasskey, passkeysAvailable } from "../lib/passkey.ts";
import { Card, Stepper, Words } from "./bits.tsx";

type Step = { kind: "start" } | { kind: "write"; phrase: string } | { kind: "check"; phrase: string } | { kind: "import" } | { kind: "protect"; phrase: string; origin: "create" | "import" };

const CREATE_STEPS = ["Write down", "Confirm", "Protect"] as const;
const IMPORT_STEPS = ["Enter phrase", "Protect"] as const;

export function Onboarding({ network, onDone, onIntro }: { network: Network; onDone: (phrase: string, record: VaultRecord) => void; onIntro: (visible: boolean) => void }) {
  const [step, setStep] = useState<Step>({ kind: "start" });
  useEffect(() => onIntro(step.kind === "start"), [step.kind, onIntro]);

  if (step.kind === "start") {
    return (
      <Card className="w-welcome">
        <div className="w-welcome__head">
          <h2 className="w-card__title">Set up your wallet</h2>
          <p className="w-muted">About three minutes. Have a pen and paper ready: you will write down 24 words.</p>
        </div>
        <ul className="w-points">
          <Point icon="lock" title="Your keys stay on this device">Nobody, Swanomaly included, can see them or recover them for you.</Point>
          <Point icon="shield-check" title="One recovery phrase is the only backup">24 words, written on paper. With them you can restore this wallet anywhere.</Point>
          <Point icon="layers" title="Two keys on every payment">Your primary address is a hybrid address, starting with {addressPrefix(network)}: Ed25519 and the quantum-resistant ML-DSA-65 both sign.</Point>
          <Point icon="wallet" title="Made for everyday amounts">Keep savings in the desktop or mobile wallet.</Point>
        </ul>
        <div className="w-actions w-actions--stack">
          <Button variant="primary" size="lg" fullWidth onClick={() => setStep({ kind: "write", phrase: newRecoveryPhrase() })}>
            Create a new wallet
          </Button>
          <Button variant="secondary" size="lg" fullWidth onClick={() => setStep({ kind: "import" })}>
            Import a recovery phrase
          </Button>
        </div>
        <p className="w-muted w-center">Network: {networkLabel(network)}</p>
      </Card>
    );
  }
  if (step.kind === "write") return <WritePhrase phrase={step.phrase} onBack={() => setStep({ kind: "start" })} onNext={() => setStep({ kind: "check", phrase: step.phrase })} />;
  if (step.kind === "check") return <CheckPhrase phrase={step.phrase} onBack={() => setStep({ kind: "write", phrase: step.phrase })} onNext={() => setStep({ kind: "protect", phrase: step.phrase, origin: "create" })} />;
  if (step.kind === "import") return <ImportPhrase onBack={() => setStep({ kind: "start" })} onNext={(phrase) => setStep({ kind: "protect", phrase, origin: "import" })} />;
  return <Protect phrase={step.phrase} origin={step.origin} onBack={() => setStep(step.origin === "create" ? { kind: "check", phrase: step.phrase } : { kind: "import" })} onDone={onDone} />;
}

function Point({ icon, title, children }: { icon: IconName; title: string; children: ReactNode }) {
  return (
    <li>
      <span className="w-points__icon" aria-hidden="true">
        <Icon name={icon} size={20} />
      </span>
      <span>
        <strong>{title}</strong>
        <span className="w-muted">{children}</span>
      </span>
    </li>
  );
}

function WritePhrase({ phrase, onBack, onNext }: { phrase: string; onBack: () => void; onNext: () => void }) {
  const [shown, setShown] = useState(false);
  const [saved, setSaved] = useState(false);
  return (
    <div className="w-flow">
      <Stepper steps={CREATE_STEPS} current={0} label="Wallet setup" />
      <Card>
        <p className="w-eyebrow">Step 1 of 3</p>
        <h2 className="w-card__title">Write down your recovery phrase</h2>
        <Banner tone="warning" title="Anyone who has these words controls your funds">
          Swanomaly cannot recover them if you lose them, and will never ask you for them.
        </Banner>
        <ul className="w-list">
          <li>Write the 24 words on paper, in this order. Make two copies and keep them in two different safe places.</li>
          <li>Do not take a screenshot, copy them into a notes app, or store them online.</li>
          <li>Never type them into a website or tell them to anyone, even someone who says they work for Swanomaly.</li>
        </ul>
        {shown ? (
          <Words phrase={phrase} />
        ) : (
          <div className="w-veil">
            <p className="w-muted">Make sure nobody can see your screen, then show the words.</p>
            <Button variant="secondary" iconStart="eye" onClick={() => setShown(true)}>
              Show the 24 words
            </Button>
          </div>
        )}
        <Checkbox label="I wrote down all 24 words, in order." checked={saved} disabled={!shown} onChange={(e) => setSaved(e.target.checked)} />
        <div className="w-actions">
          <Button variant="secondary" size="lg" iconStart="arrow-left" onClick={onBack}>
            Back
          </Button>
          <Button variant="primary" size="lg" disabled={!saved} iconEnd="arrow-right" onClick={onNext}>
            Continue
          </Button>
        </div>
      </Card>
    </div>
  );
}

function CheckPhrase({ phrase, onBack, onNext }: { phrase: string; onBack: () => void; onNext: () => void }) {
  const words = phrase.split(" ");
  // Three distinct positions to confirm, picked once per visit.
  const asked = useMemo(() => {
    const picks = new Set<number>();
    const r = crypto.getRandomValues(new Uint32Array(16));
    for (const x of r) if (picks.size < 3) picks.add(x % 24);
    return [...picks].sort((a, b) => a - b);
  }, []);
  const [answers, setAnswers] = useState<Record<number, string>>({});
  const right = (i: number) => (answers[i] ?? "").trim().toLowerCase() === words[i];
  const ok = asked.every(right);
  return (
    <div className="w-flow">
      <Stepper steps={CREATE_STEPS} current={1} label="Wallet setup" />
      <Card>
        <p className="w-eyebrow">Step 2 of 3</p>
        <h2 className="w-card__title">Check your recovery phrase</h2>
        <p className="w-muted">Type the words you wrote down. This proves the paper is right before the wallet depends on it. If a word is wrong, go back and read your paper again.</p>
        <form
          className="w-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (ok) onNext();
          }}
        >
          {asked.map((i) => (
            <Input
              key={i}
              label={`Word ${i + 1}`}
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              value={answers[i] ?? ""}
              onChange={(e) => setAnswers({ ...answers, [i]: e.target.value })}
              suffix={right(i) ? <Icon name="check-circle" size={20} label="Correct" /> : null}
            />
          ))}
          <div className="w-actions">
            <Button variant="secondary" size="lg" iconStart="arrow-left" onClick={onBack}>
              Back to the words
            </Button>
            <Button type="submit" variant="primary" size="lg" disabled={!ok} iconEnd="arrow-right">
              Continue
            </Button>
          </div>
        </form>
      </Card>
    </div>
  );
}

function ImportPhrase({ onBack, onNext }: { onBack: () => void; onNext: (phrase: string) => void }) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const count = text.trim() === "" ? 0 : text.trim().split(/\s+/).length;
  return (
    <div className="w-flow">
      <Stepper steps={IMPORT_STEPS} current={0} label="Wallet setup" />
      <Card>
        <h2 className="w-card__title">Import a recovery phrase</h2>
        <p className="w-muted">Restore a wallet from its 24 words. Type or paste them in order, separated by spaces. Do this only on a device you trust.</p>
        <form
          className="w-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (isRecoveryPhrase(text)) onNext(text.trim().toLowerCase().split(/\s+/).join(" "));
            else setError("This is not a valid 24-word recovery phrase. A word is misspelled or missing, or the order is wrong. Check each word against your paper.");
          }}
        >
          <div className="swn-field" data-invalid={error ? true : undefined}>
            <label className="swn-label" htmlFor="phrase-in">
              24 words, separated by spaces
            </label>
            <div className="swn-control">
              <textarea
                id="phrase-in"
                className="swn-input w-textarea"
                autoComplete="off"
                autoCapitalize="none"
                spellCheck={false}
                aria-invalid={error ? true : undefined}
                aria-describedby="phrase-count phrase-error"
                value={text}
                onChange={(e) => {
                  setText(e.target.value);
                  setError(null);
                }}
              />
            </div>
            <p className="swn-hint" id="phrase-count">
              {count} of 24 words
            </p>
            {error ? (
              <p className="swn-error" id="phrase-error" role="alert">
                <Icon name="alert" size={16} />
                <span>{error}</span>
              </p>
            ) : null}
          </div>
          <div className="w-actions">
            <Button variant="secondary" size="lg" iconStart="arrow-left" onClick={onBack}>
              Back
            </Button>
            <Button type="submit" variant="primary" size="lg" iconEnd="arrow-right" disabled={count === 0}>
              Continue
            </Button>
          </div>
        </form>
      </Card>
    </div>
  );
}

function Protect({ phrase, origin, onBack, onDone }: { phrase: string; origin: "create" | "import"; onBack: () => void; onDone: (phrase: string, record: VaultRecord) => void }) {
  const [canPasskey, setCanPasskey] = useState(false);
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState<"passkey" | "password" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  useEffect(() => {
    void passkeysAvailable().then(setCanPasskey);
  }, []);

  const withPasskey = async () => {
    setBusy("passkey");
    setError(null);
    try {
      const salt = newPrfSalt();
      const { credentialId, prf } = await createPasskey(salt);
      onDone(phrase, await lockWithPasskey(phrase, prf, credentialId, salt));
    } catch (e) {
      setError(`${e instanceof Error ? e.message : "The passkey could not be created."} You can use a password instead.`);
      setBusy(null);
    }
  };
  const withPassword = async () => {
    if (password.length < 12) return setPasswordError("Use at least 12 characters. A few random words make a strong password that is easy to remember.");
    if (password !== confirm) return setPasswordError("The two passwords differ. Type the same one twice.");
    setBusy("password");
    setError(null);
    setPasswordError(null);
    try {
      onDone(phrase, await lockWithPassword(phrase, password));
    } catch (e) {
      setError(e instanceof Error ? e.message : "Encryption failed.");
      setBusy(null);
    }
  };

  const steps = origin === "create" ? CREATE_STEPS : IMPORT_STEPS;
  return (
    <div className="w-flow">
      <Stepper steps={steps} current={steps.length - 1} label="Wallet setup" />
      <Card>
        <p className="w-eyebrow">{origin === "create" ? "Step 3 of 3" : "Step 2 of 2"}</p>
        <h2 className="w-card__title">Choose how to unlock this wallet</h2>
        <p className="w-muted">The recovery phrase is encrypted in this browser before it is stored. Choose what opens it.</p>
        {canPasskey ? (
          <div className="w-option">
            <div>
              <p className="w-setting__label">Passkey</p>
              <p className="w-muted">Face, fingerprint or device PIN. Needs a passkey with the PRF extension. A device lock without a password to remember.</p>
            </div>
            <Button variant="primary" iconStart="lock" loading={busy === "passkey"} disabled={busy !== null} onClick={() => void withPasskey()}>
              Use a passkey
            </Button>
          </div>
        ) : null}
        <form
          className="w-form"
          onSubmit={(e) => {
            e.preventDefault();
            void withPassword();
          }}
        >
          {canPasskey ? <p className="w-setting__label">Or a password</p> : null}
          <Input label="Password" type="password" autoComplete="new-password" value={password} onChange={(e) => { setPassword(e.target.value); setPasswordError(null); }} hint="At least 12 characters. It never leaves this browser, and nobody can reset it for you." />
          <StrengthMeter password={password} />
          <Input label="Password again" type="password" autoComplete="new-password" value={confirm} onChange={(e) => { setConfirm(e.target.value); setPasswordError(null); }} error={passwordError ?? undefined} />
          {error ? <Banner tone="danger" title="Could not protect the wallet">{error}</Banner> : null}
          <div className="w-actions">
            <Button variant="secondary" size="lg" iconStart="arrow-left" onClick={onBack} disabled={busy !== null}>
              Back
            </Button>
            <Button type="submit" variant={canPasskey ? "secondary" : "primary"} size="lg" loading={busy === "password"} disabled={busy !== null}>
              Use this password
            </Button>
          </div>
        </form>
      </Card>
    </div>
  );
}

/** A three-segment meter and a sentence, by length only. It says what to do next, never that the password is "safe". */
function StrengthMeter({ password }: { password: string }) {
  const s = passwordStrength(password);
  if (s.level === "empty") return null;
  return (
    <div className="w-meter" data-level={s.level} role="status">
      <span className="w-meter__bars" aria-hidden="true">
        {[1, 2, 3].map((n) => (
          <span key={n} data-on={s.filled >= n || undefined} />
        ))}
      </span>
      <span className="w-meter__label">{s.label}</span>
    </div>
  );
}
