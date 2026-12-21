// Onboarding (§17.2, §17.3, §17.4): create or restore a wallet with the §17.3 derivation, the recovery phrase with its safety
// copy, a check of three words (or, on a restore, the addresses the phrase opens), then how the wallet is locked (the device lock
// on a phone, a password in the browser preview).
import { useMemo, useState } from "react";
import { Text, View } from "react-native";

import { CHAIN_ID, type Network, accountKey, isRecoveryPhrase, newRecoveryPhrase, primaryAddress, walletAccounts, wipeKeys } from "@swanomaly/wallet";

import { HybridNote } from "./bits.tsx";
import { Rise, Stamp } from "./motion.tsx";
import { isWeb, kv, savePhrase } from "./platform.ts";
import { usePalette } from "./theme.ts";
import { AddressChunks, Banner, Body, Button, Card, Check, Field, H1, HiddenH1, Icon, type IconName, Stepper, Toggle, Words } from "./ui.tsx";
import { SealImage } from "./wow.tsx";
import { addressPrefix, networkLine } from "./words.ts";

type Step =
  | { kind: "start" }
  | { kind: "write"; phrase: string }
  | { kind: "check"; phrase: string }
  | { kind: "import" }
  | { kind: "restore"; phrase: string }
  | { kind: "lock"; phrase: string; origin: "create" | "import" };

export const CREATE_STEPS = ["Write down", "Confirm", "Protect"] as const;
export const IMPORT_STEPS = ["Enter phrase", "Check", "Protect"] as const;

export function Onboarding({ network, onDone }: { network: Network; onDone: (phrase: string) => void }) {
  const [step, setStep] = useState<Step>({ kind: "start" });
  if (step.kind === "start") return <Start network={network} onCreate={() => setStep({ kind: "write", phrase: newRecoveryPhrase() })} onImport={() => setStep({ kind: "import" })} />;
  return (
    <View style={{ gap: 16 }}>
      <HiddenH1>Set up your wallet</HiddenH1>
      {step.kind === "write" ? <Write phrase={step.phrase} onBack={() => setStep({ kind: "start" })} onNext={() => setStep({ kind: "check", phrase: step.phrase })} /> : null}
      {step.kind === "check" ? <CheckPhrase phrase={step.phrase} onBack={() => setStep({ kind: "write", phrase: step.phrase })} onNext={() => setStep({ kind: "lock", phrase: step.phrase, origin: "create" })} /> : null}
      {step.kind === "import" ? <Import onBack={() => setStep({ kind: "start" })} onNext={(phrase) => setStep({ kind: "restore", phrase })} /> : null}
      {step.kind === "restore" ? <RestoreCheck network={network} phrase={step.phrase} onBack={() => setStep({ kind: "import" })} onNext={() => setStep({ kind: "lock", phrase: step.phrase, origin: "import" })} /> : null}
      {step.kind === "lock" ? <Lock network={network} phrase={step.phrase} origin={step.origin} onBack={() => setStep(step.origin === "create" ? { kind: "check", phrase: step.phrase } : { kind: "restore", phrase: step.phrase })} onDone={onDone} /> : null}
    </View>
  );
}

function Point({ icon, title, children }: { icon: IconName; title: string; children: string }) {
  const p = usePalette();
  return (
    <View style={{ flexDirection: "row", gap: 14, alignItems: "flex-start" }}>
      <View style={{ width: 40, height: 40, borderRadius: 8, borderWidth: 1, borderColor: p.hairline, backgroundColor: p.bg, alignItems: "center", justifyContent: "center" }}>
        <Icon name={icon} size={20} />
      </View>
      <View style={{ flex: 1, gap: 2 }}>
        <Text style={{ color: p.text, fontWeight: "600", fontSize: 16, lineHeight: 22 }}>{title}</Text>
        <Text style={{ color: p["text-secondary"], fontSize: 15, lineHeight: 22 }}>{children}</Text>
      </View>
    </View>
  );
}

/** Brand art for the welcome screen: a wax seal drawn by the same code as the seals of blocks, from a fixed value. */
const ART_HASH = "5eed0f3a9c71b2d84e6a1c05f7d93b28a4e61c0d5b7f9283a6c4d1e0f5b7a392";

function Start({ network, onCreate, onImport }: { network: Network; onCreate: () => void; onImport: () => void }) {
  const p = usePalette();
  const device = isWeb ? "device" : "phone";
  const prefix = addressPrefix(network);
  return (
    <Rise>
      <View style={{ alignItems: "center", gap: 6, paddingTop: 8 }}>
        <Stamp id={ART_HASH} size={156}>
          <SealImage hash={ART_HASH} height={1} table={1003} size={156} label="Swanomaly seal" />
        </Stamp>
      </View>
      <H1 lead={isWeb ? "Keys and signing stay on this device. The recovery phrase is encrypted before it is stored." : "Keys and signing stay on this phone. The recovery phrase goes to the phone's secure storage."}>{`Your keys, sealed on this ${device}`}</H1>
      <Card title="Set up your wallet">
        <View style={{ gap: 16 }}>
          <Point icon="lock" title={`Your keys stay on this ${device}`}>Nobody, Swanomaly included, can see them or recover them for you.</Point>
          <Point icon="shield" title="A hybrid address, two keys">{`Your main address starts with ${prefix}. It is protected by an Ed25519 key and an ML-DSA-65 key, one of them quantum-resistant.`}</Point>
          <Point icon="refresh" title="Two accounts from one phrase">The same 24 words open your hybrid account (primary) and a classical account. Both stay visible, so nothing sent to either is ever out of sight.</Point>
          <Point icon="eye" title="One recovery phrase is the only backup">24 words, written on paper. With them you can restore this wallet anywhere.</Point>
          <Point icon="home" title="Made for everyday amounts">Keep savings in the desktop wallet.</Point>
        </View>
        <HybridNote chainId={CHAIN_ID[network]} />
        <Button label="Create a new wallet" onPress={onCreate} testID="create-wallet" />
        <Button kind="secondary" label="Import a recovery phrase" onPress={onImport} />
        <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: network === "mainnet" ? p.live : p.warning }} />
          <Body muted small>{networkLine(network)}</Body>
        </View>
      </Card>
    </Rise>
  );
}

function Write({ phrase, onBack, onNext }: { phrase: string; onBack: () => void; onNext: () => void }) {
  const p = usePalette();
  const [shown, setShown] = useState(false);
  const [saved, setSaved] = useState(false);
  return (
    <>
      <Stepper steps={CREATE_STEPS} current={0} label="Wallet setup" />
      <Card title="Write down your recovery phrase">
        <Banner tone="warning" title="Anyone who has these words controls your funds">Swanomaly cannot recover them if you lose them, and will never ask you for them.</Banner>
        <View style={{ gap: 6 }}>
          <Body small muted>Write the 24 words on paper, in this order. Make two copies and keep them in two different safe places.</Body>
          <Body small muted>Do not take a screenshot, copy them into a notes app, or store them online.</Body>
          <Body small muted>Never type them into a website or tell them to anyone, even someone who says they work for Swanomaly.</Body>
        </View>
        {shown ? (
          <Words phrase={phrase} />
        ) : (
          <View style={{ borderWidth: 1, borderStyle: "dashed", borderColor: p["control-border"], borderRadius: 8, padding: 16, gap: 12, alignItems: "center" }}>
            <Body muted>Make sure nobody can see your screen, then show the words.</Body>
            <Button kind="secondary" icon="eye" label="Show the 24 words" onPress={() => setShown(true)} testID="show-words" />
          </View>
        )}
        <Check label="I wrote down all 24 words, in order." value={saved && shown} onChange={(v) => shown && setSaved(v)} testID="written" />
        <View style={{ flexDirection: "row", gap: 12 }}>
          <Button grow kind="secondary" icon="left" label="Back" onPress={onBack} />
          <Button grow label="Continue" iconEnd="right" disabled={!saved || !shown} onPress={onNext} testID="written-next" />
        </View>
      </Card>
    </>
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
    <>
      <Stepper steps={CREATE_STEPS} current={1} label="Wallet setup" />
      <Card title="Check your recovery phrase">
        <Body muted>Type the words you wrote down. This proves the paper is right before the wallet depends on it.</Body>
        {asked.map((i) => (
          <Field key={i} label={`Word ${i + 1}`} value={answers[i] ?? ""} onChangeText={(t) => setAnswers({ ...answers, [i]: t })} spellCheck={false} />
        ))}
        <View style={{ flexDirection: "row", gap: 12 }}>
          <Button grow kind="secondary" icon="left" label="Back" onPress={onBack} />
          <Button grow label="Continue" iconEnd="right" disabled={!ok} onPress={onNext} />
        </View>
      </Card>
    </>
  );
}

function Import({ onBack, onNext }: { onBack: () => void; onNext: (phrase: string) => void }) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const count = text.trim() === "" ? 0 : text.trim().split(/\s+/).length;
  return (
    <>
      <Stepper steps={IMPORT_STEPS} current={0} label="Wallet setup" />
      <Card title="Import a recovery phrase">
        <Body muted>Restore a wallet from its 24 words. Type or paste them in order, separated by spaces. Do this only on a device you trust.</Body>
        <Field label="24 words" multiline value={text} onChangeText={(t) => { setText(t); setError(null); }} error={error} hint={`${count} of 24 words`} spellCheck={false} />
        <View style={{ flexDirection: "row", gap: 12 }}>
          <Button grow kind="secondary" icon="left" label="Back" onPress={onBack} />
          <Button grow label="Continue" iconEnd="right" disabled={count === 0} onPress={() => (isRecoveryPhrase(text) ? onNext(text.trim().toLowerCase().split(/\s+/).join(" ")) : setError("This is not a valid 24-word recovery phrase. A word is misspelled or missing, or the order is wrong. Check each word against your paper."))} />
        </View>
      </Card>
    </>
  );
}

/** The restore check: the addresses this phrase opens, to compare with the ones the person knows before anything is stored. */
function RestoreCheck({ network, phrase, onBack, onNext }: { network: Network; phrase: string; onBack: () => void; onNext: () => void }) {
  const addresses = useMemo(() => {
    const key = accountKey(phrase, network, 0);
    try {
      const a = walletAccounts(key, network);
      return { hybrid: a.hybrid.address, classical: a.classical.address };
    } finally {
      wipeKeys(key);
    }
  }, [phrase, network]);
  return (
    <>
      <Stepper steps={IMPORT_STEPS} current={1} label="Wallet setup" />
      <Card title="Is this your wallet?">
        <Body muted>These two addresses come from the words you entered. Compare the first and the last group with an address you already know. If they differ, a word is wrong: go back and check your paper.</Body>
        <View style={{ gap: 8 }}>
          <Body strong>Hybrid address (primary)</Body>
          <AddressChunks address={addresses.hybrid} check testID="restore-hybrid" />
        </View>
        <View style={{ gap: 8 }}>
          <Body strong>Classical address</Body>
          <AddressChunks address={addresses.classical} check testID="restore-classical" />
          <Body muted small>Earlier wallets used this kind of address. Funds sent to it are yours and stay visible in the wallet.</Body>
        </View>
        <View style={{ flexDirection: "row", gap: 12 }}>
          <Button grow kind="secondary" icon="left" label="Check the words" onPress={onBack} />
          <Button grow label="This is my wallet" iconEnd="right" onPress={onNext} testID="restore-ok" />
        </View>
      </Card>
    </>
  );
}

function Lock({ network, phrase, origin, onBack, onDone }: { network: Network; phrase: string; origin: "create" | "import"; onBack: () => void; onDone: (phrase: string) => void }) {
  const [password, setPassword] = useState("");
  const [deviceLock, setDeviceLock] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const steps = origin === "create" ? CREATE_STEPS : IMPORT_STEPS;
  const save = async () => {
    if (isWeb && password.length < 12) return setError("Use at least 12 characters. A few random words make a strong password that is easy to remember.");
    setBusy(true);
    setError(null);
    try {
      await savePhrase(network, phrase, isWeb ? password : null, deviceLock);
      // The stored label is the primary (hybrid) address; the keys of this check are wiped at once.
      const key = accountKey(phrase, network, 0);
      const address = primaryAddress(key, network);
      wipeKeys(key);
      await kv.set(`address-${network}`, address);
      onDone(phrase);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  return (
    <>
      <Stepper steps={steps} current={steps.length - 1} label="Wallet setup" />
      <Card title="Lock the wallet">
        {isWeb ? (
          <>
            <Body muted>In the browser preview the phrase is encrypted with a password (Argon2id) before it is stored. On a phone, Face ID, Touch ID or the fingerprint sensor protects it.</Body>
            <Field label="Password" secureTextEntry value={password} onChangeText={(t) => { setPassword(t); setError(null); }} hint="At least 12 characters. It never leaves this browser, and nobody can reset it for you." testID="lock-password" />
          </>
        ) : (
          <>
            <Body muted>The phrase goes to the phone's secure storage. You can ask for Face ID, Touch ID, the fingerprint sensor or your passcode each time the wallet opens.</Body>
            <Toggle label="Device lock" help={deviceLock ? "Opening the wallet and sending a payment ask for your biometrics or passcode." : "The wallet opens without asking. Payments still ask you to confirm."} value={deviceLock} onChange={setDeviceLock} testID="device-lock" />
          </>
        )}
        {error ? <Banner tone="danger" title="Could not protect the wallet">{error}</Banner> : null}
        <Button label={busy ? "Saving…" : "Save the wallet"} disabled={busy} onPress={() => void save()} testID="save-wallet" />
        <Button kind="secondary" icon="left" label="Back" disabled={busy} onPress={onBack} />
      </Card>
    </>
  );
}
