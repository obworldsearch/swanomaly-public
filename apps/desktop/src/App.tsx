// The desktop app shell (§17.3): a designed loading and failure state, onboarding until done, then the side navigation, the
// screens, the attention banner and the block-found celebration.
import { useCallback, useEffect, useRef, useState } from "react";

import { Logo } from "@swanomaly/ui/react";
import { StageRoot } from "@swanomaly/ui/stage";
import { Badge, Banner, Button, ErrorState, Icon, type IconName, LiveIndicator } from "@swanomaly/ui/components";

import { AIScreen } from "./AI.tsx";
import { BlockFound } from "./BlockFound.tsx";
import { Dashboard } from "./Dashboard.tsx";
import { DevicesScreen } from "./Devices.tsx";
import { Diagnostics } from "./Diagnostics.tsx";
import { EarningsScreen } from "./Earnings.tsx";
import { Glyph, type GlyphName } from "./glyphs.tsx";
import { LiveProvider, useLive } from "./live.tsx";
import { NetworkScreen } from "./Network.tsx";
import { Onboarding } from "./Onboarding.tsx";
import { ScienceScreen } from "./Science.tsx";
import { scenePace } from "./celebration.ts";
import { useFocused } from "./hooks.ts";
import { SealsScreen } from "./Seals.tsx";
import { SettingsScreen } from "./Settings.tsx";
import { type State, commands, message } from "./commands.ts";
import { type Screen } from "./status.ts";
import { UpdatesScreen } from "./Updates.tsx";
import { WalletScreen } from "./Wallet.tsx";
import { shortState } from "./status.ts";
import { currentRate, rateParts } from "./heartbeat.ts";

interface NavItem {
  id: Screen;
  label: string;
  icon: IconName | GlyphName;
  glyph?: boolean;
}

const GROUPS: Array<{ label: string; items: NavItem[] }> = [
  {
    label: "Mine",
    items: [
      { id: "Dashboard", label: "Dashboard", icon: "grid", glyph: true },
      { id: "AI", label: "AI models", icon: "ai", glyph: true },
      { id: "Devices", label: "Devices", icon: "cpu" },
      { id: "Earnings", label: "Earnings", icon: "coins", glyph: true },
      { id: "Seals", label: "Seals", icon: "seal", glyph: true },
    ],
  },
  { label: "Volunteer", items: [{ id: "Science", label: "Science", icon: "ai", glyph: true }] },
  { label: "Money", items: [{ id: "Wallet", label: "Wallet", icon: "wallet" }] },
  {
    label: "System",
    items: [
      { id: "Network", label: "Network and pool", icon: "globe", glyph: true },
      { id: "Settings", label: "Settings", icon: "settings" },
      { id: "Diagnostics", label: "Diagnostics", icon: "list", glyph: true },
      { id: "Updates", label: "Updates", icon: "download" },
    ],
  },
];

function BootScreen() {
  return (
    <main className="dk-boot" id="main">
      <h1 className="swn-sr">Swanomaly Miner</h1>
      <Logo size="lg" label="Miner" />
      <div role="status" aria-busy="true" className="dk-boot__bar">
        <span className="swn-sr">Starting the miner</span>
        <span className="swn-skeleton" data-shape="block" style={{ inlineSize: "14rem", blockSize: "0.5rem" }} aria-hidden="true" />
      </div>
    </main>
  );
}

function BootError({ error, retry }: { error: string; retry: () => void }) {
  return (
    <main className="dk-boot" id="main">
      <h1 className="swn-sr">Swanomaly Miner</h1>
      <Logo size="lg" label="Miner" />
      <div className="dk-boot__error">
        <ErrorState
          headingLevel={2}
          title="The miner could not start its core"
          icon="alert"
          actions={
            <Button variant="primary" onClick={retry}>
              Try again
            </Button>
          }
        >
          Close the app and open it again. If this keeps happening, restart your computer, or reinstall the app: your wallet stays in the system keychain.
          <details className="dk-tech">
            <summary>Technical detail</summary>
            <code>{error}</code>
          </details>
        </ErrorState>
      </div>
    </main>
  );
}

function SideNav({ screen, go }: { screen: Screen; go: (s: Screen) => void }) {
  const L = useLive();
  const st = L.status;
  const rate = rateParts(currentRate(L.miner.running, L.miner.attempts_per_second, L.miner.mining_table));
  return (
    <nav aria-label="Main" className="dk-nav" data-theme="ink">
      <div className="dk-nav__brand">
        <Logo size="sm" label="Miner" />
      </div>
      {GROUPS.map((g) => (
        <div key={g.label} className="dk-nav__group" role="group" aria-label={g.label}>
          <p className="dk-nav__label" aria-hidden="true">
            {g.label}
          </p>
          {g.items.map((it) => (
            <button key={it.id} type="button" className="dk-nav__item" aria-current={screen === it.id ? "page" : undefined} onClick={() => go(it.id)} data-attention={(it.id === "Network" && st.kind === "node-unreachable") || (it.id === "Devices" && st.kind === "paused-heat") || (it.id === "Diagnostics" && st.kind === "error") || undefined}>
              {it.glyph ? <Glyph name={it.icon as GlyphName} size={16} /> : <Icon name={it.icon as IconName} size={16} />}
              <span>{it.label}</span>
              {(it.id === "Network" && st.kind === "node-unreachable") || (it.id === "Devices" && st.kind === "paused-heat") || (it.id === "Diagnostics" && st.kind === "error") ? (
                <>
                  <span className="dk-nav__dot" aria-hidden="true" />
                  <span className="swn-sr">needs attention</span>
                </>
              ) : null}
            </button>
          ))}
        </div>
      ))}
      <div className="dk-nav__status" data-tone={st.tone}>
        <div className="dk-nav__state">
          {st.kind === "running" ? <LiveIndicator state="live" label={shortState(st)} /> : <Badge tone={st.tone === "live" ? "live" : st.tone} icon={st.attention ? "alert" : undefined} dot={!st.attention}>{shortState(st)}</Badge>}
        </div>
        <p className="dk-nav__meta" data-testid="nav-status">
          {L.state.config.network}
          {rate ? ` · ${rate.figure} ${rate.unit}` : ""}
        </p>
      </div>
    </nav>
  );
}

/** A download that carries a test network says so on every screen, the first one included. */
function TestBuildBanner({ state }: { state: State }) {
  return state.test_network ? (
    <div className="dk-attention">
      <Banner tone="warning" title="TEST BUILD: this is not the Swanomaly mainnet">
        It carries a temporary test genesis. Its coins have no value. Never type a real recovery phrase here.
      </Banner>
    </div>
  ) : null;
}

function AttentionBanner({ go }: { go: (s: Screen) => void }) {
  const { status: s } = useLive();
  if (!s.attention) return null;
  return (
    <Banner
      tone={s.tone === "danger" ? "danger" : "warning"}
      title={s.headline}
      action={
        s.action?.kind === "open" ? (
          <Button variant="secondary" size="sm" onClick={() => go((s.action as { screen: Screen }).screen)}>
            {s.action.label}
          </Button>
        ) : undefined
      }
    >
      {s.detail}
    </Banner>
  );
}

function Shell() {
  const L = useLive();
  const [screen, setScreen] = useState<Screen>("Dashboard");
  const first = useRef(true);
  const main = useRef<HTMLElement>(null);
  const go = useCallback((s: Screen) => setScreen(s), []);

  // After a screen change, focus moves to the new page title: keyboard and screen-reader users land on the new content.
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    main.current?.querySelector<HTMLElement>("[data-page-title]")?.focus({ preventScroll: true });
    main.current?.scrollTo?.({ top: 0 });
    window.scrollTo({ top: 0 });
  }, [screen]);

  useEffect(() => {
    const rate = rateParts(currentRate(L.miner.running, L.miner.attempts_per_second, L.miner.mining_table));
    document.title = `Swanomaly Miner · ${shortState(L.status)}${rate ? ` ${rate.figure} ${rate.unit}` : ""}`;
  }, [L.status, L.miner.running, L.miner.attempts_per_second, L.miner.mining_table]);

  const s = L.state;
  const pace = scenePace(L.prefs, L.miner.running, useFocused());
  // The blocks of the seal scene are links on the web pages; here a click opens the seal.
  const pick = useCallback((href: string) => {
    const height = /^\/block\/(\d+)$/.exec(href)?.[1];
    if (height) window.dispatchEvent(new CustomEvent("swanomaly:seal", { detail: Number(height) }));
  }, []);
  return (
    <StageRoot navigate={pick} pace={pace} light>
      <div className="dk-app">
        <a className="dk-skip" href="#main">
          Skip to content
        </a>
        <SideNav screen={screen} go={go} />
        <main id="main" className="dk-main" ref={main}>
          <TestBuildBanner state={s} />
          {screen !== "Dashboard" ? (
            <div className="dk-attention">
              <AttentionBanner go={go} />
            </div>
          ) : null}
          {screen === "Dashboard" ? <Dashboard go={go} /> : null}
          {screen === "AI" ? <AIScreen /> : null}
          {screen === "Science" ? <ScienceScreen /> : null}
          {screen === "Devices" ? <DevicesScreen state={s} onState={L.setState} /> : null}
          {screen === "Earnings" ? <EarningsScreen state={s} /> : null}
          {screen === "Seals" ? <SealsScreen /> : null}
          {screen === "Wallet" ? <WalletScreen state={s} onState={L.setState} /> : null}
          {screen === "Network" ? <NetworkScreen state={s} onState={L.setState} /> : null}
          {screen === "Settings" ? <SettingsScreen state={s} onState={L.setState} /> : null}
          {screen === "Diagnostics" ? <Diagnostics /> : null}
          {screen === "Updates" ? <UpdatesScreen /> : null}
        </main>
        {L.block ? (
          <BlockFound
            block={L.block}
            prefs={L.prefs}
            onClose={L.dismissBlock}
            onSeals={() => {
              L.dismissBlock();
              go("Seals");
            }}
          />
        ) : null}
      </div>
    </StageRoot>
  );
}

export function App() {
  const [state, setState] = useState<State | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    setError(null);
    commands
      .state()
      .then(setState)
      .catch((e: unknown) => setError(message(e)));
  }, []);
  useEffect(load, [load]);
  useEffect(() => {
    if (state) document.documentElement.dataset.theme = state.config.theme;
  }, [state]);

  if (error && !state) return <BootError error={error} retry={load} />;
  if (!state) return <BootScreen />;
  if (!state.config.onboarded) {
    return (
      <StageRoot pace={30} light>
        <TestBuildBanner state={state} />
        <Onboarding state={state} onState={setState} />
      </StageRoot>
    );
  }
  return (
    <LiveProvider state={state} setState={setState}>
      <Shell />
    </LiveProvider>
  );
}
