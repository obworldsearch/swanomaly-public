// The Swanomaly mobile app (§17.4, ADR 0044): onboarding, unlock, then five tabs (Home, Activity, Rigs, Explore, Settings) with
// send, receive and one payment as full-screen flows over them.
import { StatusBar } from "expo-status-bar";
import { useEffect, useMemo, useReducer, useRef, useState } from "react";
import { AppState, Pressable, ScrollView, type ScrollViewInstance, Text, View } from "react-native";
import { SafeAreaProvider, SafeAreaView } from "react-native-safe-area-context";

import { type AccountKind, type KeyPair, type Network, type WalletAccounts, accountKey, walletAccounts, wipeKeys } from "@swanomaly/wallet";

import { Activity, ActivityDetail } from "./Activity.tsx";
import { ChainProvider } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { Home } from "./Home.tsx";
import { buildNetwork, closedReason, defaultApi } from "./launch.ts";
import { type Tab, START, TABS, move } from "./nav.ts";
import { outbox } from "./outbox.ts";
import { Onboarding } from "./Onboarding.tsx";
import { deviceLockOn, forgetPhrase, hasPhrase, isWeb, kv, readPhrase } from "./platform.ts";
import { Receive } from "./Receive.tsx";
import { RigHub, type RigView } from "./rigs.ts";
import { Explore, Rigs } from "./Screens.tsx";
import { Send } from "./Send.tsx";
import { Settings } from "./Settings.tsx";
import { DISPLAY, MAX_WIDTH, PAD, PALETTES, type ThemeName, ThemeContext, usePalette } from "./theme.ts";
import { AddressChunks, Banner, Body, Button, Card, Field, H1, Icon, type IconName, Skeleton } from "./ui.tsx";
import { UNLOCK_FAILED } from "./words.ts";
import { Mark } from "./wow.tsx";

// The network is a build setting (EXPO_PUBLIC_SWANOMALY_NETWORK, devnet when not set); the mainnet stays closed until its API is set (launch.ts).
const NETWORK: Network = buildNetwork(process.env.EXPO_PUBLIC_SWANOMALY_NETWORK);
const CLOSED = closedReason(NETWORK);
const TAB_ICON: Record<Tab, IconName> = { Home: "home", Activity: "activity", Rigs: "rigs", Explore: "explore", Settings: "settings" };

// The bars and the scenes are dark in both themes, like the bars of the sites and of the desktop app.
const INK = PALETTES.ink;

type Phase = { kind: "loading" } | { kind: "new" } | { kind: "locked" } | { kind: "open"; key: KeyPair; accounts: WalletAccounts };

export function App() {
  const [theme, setTheme] = useState<ThemeName>("ink");
  const [apiBase, setApiBase] = useState(defaultApi(NETWORK, isWeb, undefined, process.env.EXPO_PUBLIC_SWANOMALY_API));
  const [explorer, setExplorer] = useState("");
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [place, dispatch] = useReducer(move, START);
  const [account, setAccount] = useState<AccountKind>("hybrid");
  const [rigs, setRigs] = useState<RigView[]>([]);
  const hub = useMemo(() => new RigHub(setRigs), []);
  const scroll = useRef<ScrollViewInstance>(null);

  useEffect(() => {
    void (async () => {
      const t = await kv.get("theme");
      if (t === "ink" || t === "paper") setTheme(t);
      const a = await kv.get("api");
      if (a !== null) setApiBase(a);
      setExplorer((await kv.get("explorer")) ?? "");
      setPhase((await hasPhrase(NETWORK)) ? { kind: "locked" } : { kind: "new" });
    })();
  }, []);

  useEffect(() => {
    if (phase.kind !== "open") return;
    void hub.start();
    return () => hub.stop();
  }, [phase.kind, hub]);

  // On a phone with the device lock on, going to the background locks the wallet.
  useEffect(() => {
    if (isWeb || phase.kind !== "open") return;
    const key = phase.key;
    const sub = AppState.addEventListener("change", (s) => {
      if (s !== "background") return;
      void deviceLockOn(NETWORK).then((on) => {
        if (!on) return;
        wipeKeys(key);
        outbox.reset();
        setPhase({ kind: "locked" });
      });
    });
    return () => sub.remove();
  }, [phase]);

  useEffect(() => scroll.current?.scrollTo({ y: 0, animated: false }), [place.tab, place.flow]);

  const open = (phrase: string) => {
    const key = accountKey(phrase, NETWORK, 0);
    // The primary address is the hybrid one; the classical address of earlier wallets stays derivable (Settings, Advanced).
    setPhase({ kind: "open", key, accounts: walletAccounts(key, NETWORK) });
    setAccount("hybrid");
    dispatch({ type: "tab", tab: "Home" });
  };

  const palette = PALETTES[theme];
  let body;
  if (CLOSED !== null) {
    body = (
      <Card>
        <H1>Mainnet</H1>
        <Banner tone="warning" title="Not open yet">
          {CLOSED}
        </Banner>
      </Card>
    );
  } else if (phase.kind === "loading") {
    body = (
      <Card>
        <Skeleton width="40%" height={20} />
        <Skeleton height={96} />
        <Skeleton width="70%" />
      </Card>
    );
  } else if (phase.kind === "new") body = <Onboarding network={NETWORK} onDone={open} />;
  else if (phase.kind === "locked") body = <Unlock onOpen={open} onForget={() => void forgetPhrase(NETWORK).then(() => setPhase({ kind: "new" }))} />;
  else {
    const ctx: Ctx = { network: NETWORK, apiBase, address: phase.accounts.hybrid.address, accounts: phase.accounts, account, setAccount, key: phase.key, rigs, hub };
    const back = () => dispatch({ type: "back" });
    const flow = place.flow;
    let view;
    if (flow?.kind === "send") view = <Send ctx={ctx} onClose={back} onActivity={(id) => dispatch({ type: "open", flow: { kind: "tx", id } })} />;
    else if (flow?.kind === "receive") view = <Receive ctx={ctx} onBack={back} />;
    else if (flow?.kind === "tx") view = <ActivityDetail ctx={ctx} id={flow.id} onBack={back} explorer={explorer || null} />;
    else if (place.tab === "Home")
      view = <Home ctx={ctx} go={{ send: () => dispatch({ type: "open", flow: { kind: "send" } }), receive: () => dispatch({ type: "open", flow: { kind: "receive" } }), activity: () => dispatch({ type: "tab", tab: "Activity" }), open: (id) => dispatch({ type: "open", flow: { kind: "tx", id } }), settings: () => dispatch({ type: "tab", tab: "Settings" }) }} />;
    else if (place.tab === "Activity") view = <Activity ctx={ctx} onOpen={(id) => dispatch({ type: "open", flow: { kind: "tx", id } })} onReceive={() => dispatch({ type: "open", flow: { kind: "receive" } })} />;
    else if (place.tab === "Rigs") view = <Rigs ctx={ctx} />;
    else if (place.tab === "Explore") view = <Explore ctx={ctx} />;
    else
      view = (
        <Settings
          ctx={ctx}
          theme={theme}
          onTheme={(t) => {
            setTheme(t);
            void kv.set("theme", t);
          }}
          apiBase={apiBase}
          onApi={(s) => {
            setApiBase(s);
            void kv.set("api", s);
          }}
          explorer={explorer}
          onExplorer={(s) => {
            setExplorer(s);
            void kv.set("explorer", s);
          }}
          onLock={() => {
            wipeKeys(phase.key);
            outbox.reset();
            setPhase({ kind: "locked" });
          }}
          onForget={() => {
            wipeKeys(phase.key);
            outbox.reset();
            void forgetPhrase(NETWORK).then(() => setPhase({ kind: "new" }));
          }}
        />
      );
    body = <ChainProvider ctx={ctx}>{view}</ChainProvider>;
  }

  return (
    <SafeAreaProvider>
      <ThemeContext.Provider value={palette}>
        <SafeAreaView style={{ flex: 1, backgroundColor: INK.bg }}>
          <StatusBar style="light" />
          <ThemeContext.Provider value={INK}>
            <Header network={NETWORK} />
          </ThemeContext.Provider>
          <ScrollView ref={scroll} role="main" keyboardShouldPersistTaps="handled" style={{ backgroundColor: palette.bg }} contentContainerStyle={{ padding: PAD, gap: 24, maxWidth: MAX_WIDTH, width: "100%", alignSelf: "center", paddingBottom: 56 }}>
            {body}
          </ScrollView>
          {phase.kind === "open" ? (
            <ThemeContext.Provider value={INK}>
              <TabBar current={place.tab} onTab={(t) => dispatch({ type: "tab", tab: t })} />
            </ThemeContext.Provider>
          ) : null}
        </SafeAreaView>
      </ThemeContext.Provider>
    </SafeAreaProvider>
  );
}

function Header({ network }: { network: Network }) {
  const p = usePalette();
  const test = network !== "mainnet";
  return (
    <View role="banner" style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingHorizontal: PAD, paddingVertical: 12, backgroundColor: p.bg }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 10 }}>
        <Mark size={20} />
        <Text accessibilityRole="header" aria-level={2} style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "600", fontSize: 20, letterSpacing: -0.7 }}>swanomaly</Text>
        <Text style={{ color: p["text-secondary"], fontSize: 15 }}>Wallet</Text>
      </View>
      <View accessible accessibilityLabel={`Network: ${network}`} style={{ flexDirection: "row", alignItems: "center", gap: 6, borderWidth: 1, borderColor: test ? p.warning : p["control-border"], borderRadius: 999, paddingHorizontal: 10, paddingVertical: 4 }}>
        <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: test ? p.warning : p.live }} />
        <Text style={{ color: p.text, fontSize: 13, fontWeight: "500" }}>{network}</Text>
      </View>
    </View>
  );
}

function TabBar({ current, onTab }: { current: Tab; onTab: (t: Tab) => void }) {
  const p = usePalette();
  return (
    <View role="navigation" aria-label="Wallet" style={{ borderTopWidth: 1, borderTopColor: p.hairline, backgroundColor: p.bg }}>
    <View accessibilityRole="tablist" style={{ flexDirection: "row", maxWidth: MAX_WIDTH, width: "100%", alignSelf: "center" }}>
      {TABS.map((t) => {
        const on = t === current;
        return (
          <Pressable key={t} accessibilityRole="tab" accessibilityLabel={t} accessibilityState={{ selected: on }} onPress={() => onTab(t)} style={{ flex: 1, minWidth: 0, minHeight: 60, paddingBottom: 8, alignItems: "center", gap: 4 }} testID={`tab-${t}`}>
            <View style={{ height: 2, width: 28, borderRadius: 1, backgroundColor: on ? p.text : "transparent", marginBottom: 6 }} />
            <Icon name={TAB_ICON[t]} size={22} color={on ? p.text : p["text-secondary"]} />
            <Text style={{ color: on ? p.text : p["text-secondary"], fontWeight: on ? "600" : "400", fontSize: 12 }} numberOfLines={1}>{t}</Text>
          </Pressable>
        );
      })}
    </View>
    </View>
  );
}

function Unlock({ onOpen, onForget }: { onOpen: (phrase: string) => void; onForget: () => void }) {
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [address, setAddress] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  useEffect(() => void kv.get(`address-${NETWORK}`).then(setAddress), []);
  const go = async () => {
    setBusy(true);
    setError(null);
    try {
      const phrase = await readPhrase(NETWORK, isWeb ? password : null);
      if (!phrase) throw new Error("no wallet on this phone");
      onOpen(phrase);
    } catch {
      setError(isWeb ? "That password did not open the wallet. Check it and try again; the wallet cannot recover a password for you." : UNLOCK_FAILED);
      setBusy(false);
    }
  };
  useEffect(() => {
    if (isWeb) return;
    void deviceLockOn(NETWORK).then((on) => {
      if (on) void go();
    });
    // Biometric prompt once when the screen opens on a phone.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return (
    <View style={{ gap: 24 }}>
      <H1 scene="cube" lead={isWeb ? "Your keys are encrypted on this device." : "Your keys are in this phone's secure storage."}>Unlock your wallet</H1>
      <Card>
        {address ? (
          <View style={{ gap: 8 }}>
            <Body muted small>Hybrid address of this wallet</Body>
            <AddressChunks address={address} />
          </View>
        ) : null}
        {isWeb ? <Field label="Password" secureTextEntry value={password} onChangeText={setPassword} error={error} testID="unlock-password" /> : <Body muted>Confirm with your fingerprint or face to open the wallet.</Body>}
        {!isWeb && error ? <Banner tone="danger">{error}</Banner> : null}
        <Button label={busy ? "Unlocking…" : "Unlock"} disabled={busy} onPress={() => void go()} testID="unlock" />
        {confirm ? (
          <>
            <Body muted>Remove this wallet from this {isWeb ? "browser" : "phone"}? Without the recovery phrase the funds are lost for good.</Body>
            <Button kind="danger" label="Remove it" onPress={onForget} />
            <Button kind="secondary" label="Keep it" onPress={() => setConfirm(false)} />
          </>
        ) : (
          <Button kind="ghost" label="Use another wallet" onPress={() => setConfirm(true)} />
        )}
      </Card>
    </View>
  );
}
