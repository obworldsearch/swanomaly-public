// Settings: security (lock, device lock, the recovery phrase after authentication), appearance, network, Advanced (the classical
// account, move and convert) and removing the wallet.
import { useEffect, useRef, useState } from "react";
import { Linking, Text, View } from "react-native";
import { SCIENCE_EXPLORER_URL } from "@swanomaly/ui/links";

import { type Ctx } from "./ctx.ts";
import { AdvancedCard, QuantumCard } from "./Advanced.tsx";
import { useChain } from "./chain.tsx";
import { Fact } from "./ui.tsx";
import { CopyButton } from "./bits.tsx";
import { addressPrefix } from "./words.ts";
import { canDeviceLock, deviceLockOn, isWeb, readPhrase, savePhrase } from "./platform.ts";
import { deviceLockHelp } from "./words.ts";
import { type ThemeName, usePalette } from "./theme.ts";
import { Rise } from "./motion.tsx";
import { AddressChunks, Badge, Banner, Body, Button, Card, Field, H1, Segmented, Toggle, Words } from "./ui.tsx";

export function Settings({ ctx, theme, onTheme, apiBase, onApi, explorer, onExplorer, onLock, onForget }: { ctx: Ctx; theme: ThemeName; onTheme: (t: ThemeName) => void; apiBase: string; onApi: (s: string) => void; explorer: string; onExplorer: (s: string) => void; onLock: () => void; onForget: () => void }) {
  const p = usePalette();
  const chain = useChain();
  const [base, setBase] = useState(apiBase);
  const [expl, setExpl] = useState(explorer);
  const [confirmForget, setConfirmForget] = useState(false);
  const [lockOn, setLockOn] = useState(true);
  const [password, setPassword] = useState("");
  const [phrase, setPhrase] = useState<string | null>(null);
  const [phraseError, setPhraseError] = useState<string | null>(null);
  const [lockError, setLockError] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    void deviceLockOn(ctx.network).then(setLockOn);
    return () => void (timer.current && clearTimeout(timer.current));
  }, [ctx.network]);

  const reveal = async () => {
    setPhraseError(null);
    try {
      const text = await readPhrase(ctx.network, isWeb ? password : null);
      if (!text) throw new Error("no wallet here");
      setPhrase(text);
      setPassword("");
      timer.current = setTimeout(() => setPhrase(null), 60_000);
    } catch {
      setPhraseError(isWeb ? "That password did not open the wallet. Check it and try again." : "The phone did not confirm it was you. Try again.");
    }
  };
  const setDeviceLock = async (on: boolean) => {
    setLockError(null);
    try {
      const text = await readPhrase(ctx.network, null);
      if (!text) throw new Error("no wallet here");
      await savePhrase(ctx.network, text, null, on);
      setLockOn(on);
    } catch {
      setLockError("The device lock was not changed. Set up a fingerprint or face unlock on this phone, confirm it, and try again.");
    }
  };

  return (
    <Rise>
      <H1 scene="cube" lead="Your accounts, security, appearance, the network and the classical address.">Settings</H1>
      <Card title="Your accounts">
        <Badge tone="success" icon="shield">Hybrid address · primary</Badge>
        <AddressChunks address={ctx.accounts.hybrid.address} testID="settings-hybrid-address" />
        <CopyButton text={ctx.accounts.hybrid.address} label="Copy address" />
        <Body muted small>{`The same 24 words open a classical account too; it stays visible below, under Advanced. Addresses of this ${ctx.network} start with ${addressPrefix(ctx.network)}.`}</Body>
      </Card>
      <Card title="Security">
        <Body muted>Locking clears the keys from this {isWeb ? "tab" : "phone"}'s memory. {isWeb ? "You unlock with your password." : lockOn ? "You unlock with your fingerprint or face." : "The wallet opens without asking until you turn the device lock on."}</Body>
        <Button kind="secondary" icon="lock" label="Lock now" onPress={onLock} testID="lock" />
        {isWeb ? null : <Toggle label="Device lock" help={canDeviceLock() ? "Ask for your fingerprint or face each time the wallet opens." : deviceLockHelp(false, false)} value={lockOn} onChange={(v) => void setDeviceLock(v)} testID="device-lock" />}
        {lockError ? <Banner tone="danger">{lockError}</Banner> : null}
        <View style={{ height: 1, backgroundColor: p.hairline }} />
        <Text style={{ color: p.text, fontWeight: "600", fontSize: 16 }}>Recovery phrase</Text>
        <Body muted>Your 24 words are the only backup. We ask you to unlock again before showing them.</Body>
        {phrase ? (
          <>
            <Words phrase={phrase} />
            <Body muted small>Hidden again in a minute. Anyone who sees these words controls your funds.</Body>
            <Button kind="secondary" label="Hide the phrase" onPress={() => setPhrase(null)} />
          </>
        ) : (
          <>
            {isWeb ? <Field label="Password" secureTextEntry value={password} onChangeText={setPassword} error={phraseError} testID="phrase-password" /> : phraseError ? <Banner tone="danger">{phraseError}</Banner> : null}
            <Button kind="secondary" icon="eye" label="Show the recovery phrase" disabled={isWeb && password === ""} onPress={() => void reveal()} testID="show-phrase" />
          </>
        )}
      </Card>
      <Card title="Appearance">
        <Segmented<ThemeName> label="Theme" value={theme} onChange={onTheme} options={[{ value: "ink", label: "Dark" }, { value: "paper", label: "Light" }]} />
      </Card>
      <Card title="Network">
        <View>
          <Fact label="Network">{ctx.network}</Fact>
          <Fact label="Address prefix">{addressPrefix(ctx.network)}</Fact>
          <Fact label="Connection">{chain.error ? "Offline" : chain.tip !== null ? "Live" : "Connecting"}</Fact>
          <Fact label="Chain height" last>{chain.tip === null ? "Not read yet" : chain.tip.toLocaleString("en-US")}</Fact>
        </View>
        <Field label="Public API" value={base} onChangeText={setBase} hint={isWeb ? "Leave empty in the browser preview (same origin)." : "The address of the public API this wallet reads and sends through."} />
        <Field label="Explorer address (optional)" value={expl} onChangeText={setExpl} hint="Adds an “Open in the explorer” link to payments." />
        <Button kind="secondary" label="Save" onPress={() => { onApi(base.trim()); onExplorer(expl.trim()); }} testID="save-network" />
      </Card>
      {ctx.network === "mainnet" ? null : (
        <Banner tone="warning" title={ctx.network === "testnet" ? "You are on the testnet" : "You are on a development network"}>
          {`This wallet is connected to the ${ctx.network}, not the mainnet. Its addresses start with ${addressPrefix(ctx.network)}, and the same recovery phrase opens separate accounts on the mainnet, whose addresses start with ${addressPrefix("mainnet")}.`}
        </Banner>
      )}
      <Card title="Science">
        <Body muted>The scientific results of the project are public and read only: {SCIENCE_EXPLORER_URL.replace("https://", "")}</Body>
        <Button kind="secondary" icon="external" label="Open the Discovery Explorer" onPress={() => void Linking.openURL(SCIENCE_EXPLORER_URL)} />
      </Card>
      <AdvancedCard ctx={ctx} />
      <QuantumCard ctx={ctx} />
      <Card title="Notifications">
        <Body muted>Push notifications for watched addresses are not part of this version. The wallet reads the network while it is open.</Body>
      </Card>
      <Card title="Remove this wallet" tone="danger">
        {confirmForget ? (
          <>
            <Body>{`Remove the wallet from this ${isWeb ? "browser" : "phone"}? Without the recovery phrase the funds are lost for good.`}</Body>
            <Button kind="danger" label={`Remove from this ${isWeb ? "browser" : "phone"}`} onPress={onForget} testID="forget" />
            <Button kind="secondary" label="Keep it" onPress={() => setConfirmForget(false)} />
          </>
        ) : (
          <>
            <Body muted>{`Deletes the encrypted wallet from this ${isWeb ? "browser" : "phone"}. Your funds stay on the network and come back when you restore the wallet from your 24-word recovery phrase.`}</Body>
            <Button kind="secondary" label="Remove the wallet…" onPress={() => setConfirmForget(true)} />
          </>
        )}
      </Card>
    </Rise>
  );
}
