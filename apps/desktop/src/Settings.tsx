// Settings: appearance, celebration, power profile, and the wallet's recovery phrase and lock (dense vault surface).
import { useState } from "react";

import { Button, Input, Segmented, Switch } from "@swanomaly/ui/components";

import { type Config, type State, commands, message } from "./commands.ts";
import { useLive } from "./live.tsx";
import { PowerChoice } from "./Onboarding.tsx";
import { Card, ErrorNote, Note, Page, Saved, Vault } from "./ui.tsx";

type Props = { state: State; onState: (s: State) => void };

function Recovery({ state, onState }: Props) {
  const [password, setPassword] = useState("");
  const [phrase, setPhrase] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  return (
    <Vault className="dk-card dk-vault-card" label="Recovery phrase, secure area">
      <div className="dk-card__head">
        <div className="dk-card__titles">
          <h2 className="dk-card__title">Recovery phrase</h2>
          <p className="dk-card__desc">The 24 words that restore this wallet. Shown only after you enter your password.</p>
        </div>
      </div>
      {phrase ? (
        <>
          <ol className="dk-words" aria-label="Recovery phrase">
            {phrase.split(" ").map((w, i) => (
              <li key={i}>
                <span className="dk-words__n">{i + 1}</span>
                <span className="dk-words__w">{w}</span>
              </li>
            ))}
          </ol>
          <Note icon="alert" tone="warning">
            Anyone who sees these words can spend your funds. Hide them when you are done.
          </Note>
          <div>
            <Button variant="secondary" onClick={() => setPhrase(null)}>
              Hide the phrase
            </Button>
          </div>
        </>
      ) : (
        <form
          className="dk-form dk-measure"
          onSubmit={(e) => {
            e.preventDefault();
            setBusy(true);
            setError(null);
            commands
              .reveal(password)
              .then((r) => {
                setPhrase(r.phrase);
                setPassword("");
              })
              .catch((err: unknown) => setError(message(err)))
              .finally(() => setBusy(false));
          }}
        >
          <Input label="Password" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} hint="Enter it again to show the 24 words." />
          {error ? <ErrorNote error={error} /> : null}
          <div className="dk-row">
            <Button type="submit" variant="secondary" loading={busy} disabled={!password}>
              Show the recovery phrase
            </Button>
            {state.wallet.unlocked ? (
              <Button type="button" variant="ghost" iconStart="lock" onClick={() => void commands.lock().then(onState)}>
                Lock the wallet
              </Button>
            ) : null}
          </div>
        </form>
      )}
    </Vault>
  );
}

export function SettingsScreen({ state, onState }: Props) {
  const L = useLive();
  const [error, setError] = useState<unknown>(null);
  const [saved, setSaved] = useState(false);
  const save = (c: Config) =>
    commands
      .saveConfig(c)
      .then((s) => {
        onState(s);
        setSaved(true);
        setError(null);
      })
      .catch((e: unknown) => setError(message(e)));
  return (
    <Page title="Settings" subtitle="Appearance, power, and your wallet's security.">
      <Card title="Appearance">
        <Segmented
          label="Theme"
          value={state.config.theme}
          options={[
            { value: "ink", label: "Dark", icon: "moon" },
            { value: "paper", label: "Light", icon: "sun" },
          ]}
          onChange={(t) => void save({ ...state.config, theme: t as Config["theme"] })}
        />
        <Switch label="Move the 3D scenes" description="They slow down while you mine and stop when another window is in use, to leave the graphics card to the miner. Turn this off to hold them still." checked={L.prefs.scenes} onChange={(e) => L.setPrefs({ ...L.prefs, scenes: e.target.checked })} />
      </Card>
      <Card title="When a block is found" description="A short light sweep and the block's details. Off automatically when your system asks for reduced motion.">
        <div className="dk-stack">
          <Switch label="Celebrate a block found" checked={L.prefs.celebrate} onChange={(e) => L.setPrefs({ ...L.prefs, celebrate: e.target.checked })} />
          <Switch label="Play a soft chime" description="Off by default. Only plays together with the celebration." checked={L.prefs.chime} disabled={!L.prefs.celebrate} onChange={(e) => L.setPrefs({ ...L.prefs, chime: e.target.checked })} />
        </div>
      </Card>
      <Card title="Power profile" description="How many of this computer's cores mining may use.">
        <PowerChoice value={state.config.power} cores={state.cores} onChange={(power) => void save({ ...state.config, power })} />
        <p className="dk-muted">Applies the next time mining starts. Temperature limits are on the Devices screen.</p>
        {saved ? <Saved>Saved</Saved> : null}
      </Card>
      {typeof state.start_with_windows === "boolean" ? (
        <Card title="Start with Windows" description="Off unless you turn it on. Only for your Windows account, without administrator rights; uninstalling the app removes it.">
          <Switch
            label="Start Swanomaly Miner when I sign in to Windows"
            description="It starts minimised and does not mine by itself."
            checked={state.start_with_windows}
            onChange={(e) =>
              void commands
                .setStartWithWindows(e.target.checked)
                .then((s) => {
                  onState(s);
                  setError(null);
                })
                .catch((err: unknown) => setError(message(err)))
            }
          />
          <Switch
            label="Also resume mining"
            description="Off unless you turn it on. If mining was on when the computer stopped, it resumes, with the node you chose. If you had stopped mining, it stays stopped."
            checked={state.start_with_windows && state.config.mine_at_sign_in}
            disabled={!state.start_with_windows}
            onChange={(e) => void save({ ...state.config, mine_at_sign_in: e.target.checked })}
          />
          <p className="dk-muted">Windows starts it once you are signed in, not before. Windows can also block it: Task Manager, Startup apps.</p>
        </Card>
      ) : null}
      {state.wallet.exists ? <Recovery state={state} onState={onState} /> : null}
      {error ? <ErrorNote error={error} /> : null}
      <p className="dk-muted">Scheduled mining is not part of this version.</p>
    </Page>
  );
}
