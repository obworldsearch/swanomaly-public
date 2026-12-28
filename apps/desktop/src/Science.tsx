// Science: optional volunteer computing. Consent, on and off, the limits, the work under way and what this computer contributed.
import { useCallback, useEffect, useState } from "react";

import { Badge, Button, Input, Switch } from "@swanomaly/ui/components";
import { SCIENCE_EXPLORER_URL } from "@swanomaly/ui/links";

import { type ScienceSettings, type ScienceView, commands, message } from "./commands.ts";
import { SCIENCE_NOTICE, gainText, measured, megabytes, stateLabel, stateTone, trafficToday } from "./science-view.ts";
import { Card, ErrorNote, Figure, Loading, Note, Page, Saved } from "./ui.tsx";

const REFRESH_MS = 2000;

function Status({ view }: { view: ScienceView }) {
  const s = view.status;
  return (
    <Card title="Now" actions={<Badge tone={stateTone(s.state)} dot>{stateLabel(s.state)}</Badge>} testId="science-status">
      <p>{s.state === "off" ? "This computer does no scientific computing." : s.detail}</p>
      {s.task && s.state !== "off" ? (
        <>
          <dl className="dk-figs">
            <Figure label="Scientific domain" value={s.domain} />
            <Figure label="Task" value={s.task} />
            <Figure label="Candidates of this unit" value={`${s.done}`} unit={`of ${s.count}`} />
          </dl>
          <Note icon="info">{s.purpose}</Note>
        </>
      ) : null}
      {s.state !== "off" ? <Note icon="link">Science server: {view.hub}</Note> : null}
    </Card>
  );
}

function Contributions({ view }: { view: ScienceView }) {
  const h = view.history;
  const server = measured(h);
  const tasks = Object.entries(h.tasks);
  return (
    <Card title="Your contributions" description="Counted on this computer. A unit is accepted when the server's check reproduces it.">
      <dl className="dk-figs">
        <Figure label="Units accepted" value={`${h.accepted}`} />
        <Figure label="Units not accepted" value={`${h.refused}`} />
        <Figure label="Candidate models trained" value={`${h.candidates}`} />
        <Figure label="Data today" value={megabytes(trafficToday(h, Date.now()))} />
      </dl>
      {server ? (
        <>
          <dl className="dk-figs">
            <Figure label="Models of yours that became the best" value={`${server.champions}`} />
            <Figure label="Error they removed" value={gainText(server.gainPpm)} />
          </dl>
          <Note icon="info">Measured by the server since it last started, on the records it uses to choose models. A gain there is not yet a gain on new data, and it is not a discovery.</Note>
        </>
      ) : (
        <Note icon="info">The server has not measured anything for this computer yet.</Note>
      )}
      {tasks.length > 0 ? (
        <table className="dk-science-table">
          <thead>
            <tr>
              <th scope="col">Domain</th>
              <th scope="col">What it is for</th>
              <th scope="col">Accepted</th>
              <th scope="col">Not accepted</th>
            </tr>
          </thead>
          <tbody>
            {tasks.map(([name, t]) => (
              <tr key={name}>
                <th scope="row">{t.domain}</th>
                <td>{t.purpose}</td>
                <td>{t.accepted}</td>
                <td>{t.refused}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : null}
      {view.identifiers.length > 0 ? (
        <Note icon="info">
          Your name in the collective statistics: {view.identifiers.map((i) => `${i.public_id} (${i.device})`).join(", ")}.
          {view.statistics_link ? <> Your statistics: <code>{view.statistics_link}</code></> : null}
        </Note>
      ) : null}
    </Card>
  );
}

function Everyone({ view }: { view: ScienceView }) {
  const c = view.history.collective;
  if (!c) return null;
  return (
    <Card title="All volunteers together" description="The server's public figures, as last read while this computer was taking part.">
      <dl className="dk-figs">
        <Figure label="Identities seen" value={`${c.identities}`} />
        <Figure label="Active in the last 10 minutes" value={`${c.active}`} />
        <Figure label="Units validated" value={`${c.validated}`} unit={`of ${c.returned} returned`} />
      </dl>
      <Note icon="info">An identity is the pseudonym of one device, not a person. More participants have improved the current models very little so far.</Note>
    </Card>
  );
}

function Recent({ view }: { view: ScienceView }) {
  const last = view.history.entries.slice(-10).reverse();
  if (last.length === 0) return null;
  return (
    <Card title="Last units">
      <table className="dk-science-table">
        <thead>
          <tr>
            <th scope="col">Time</th>
            <th scope="col">Task</th>
            <th scope="col">Device</th>
            <th scope="col">Candidates</th>
            <th scope="col">Result</th>
          </tr>
        </thead>
        <tbody>
          {last.map((e, i) => (
            <tr key={`${e.unix}-${i}`}>
              <th scope="row">{new Date(e.unix * 1000).toLocaleString()}</th>
              <td>{e.domain} ({e.task})</td>
              <td>{e.device}</td>
              <td>{e.candidates}</td>
              <td>{e.verdict === "ok" ? "accepted" : `not accepted: ${e.verdict}`}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Card>
  );
}

export function ScienceScreen() {
  const [view, setView] = useState<ScienceView | null>(null);
  const [draft, setDraft] = useState<ScienceSettings | null>(null);
  const [agreed, setAgreed] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    commands.science().then(setView).catch((e: unknown) => setError(message(e)));
  }, []);
  useEffect(() => {
    load();
    const timer = setInterval(load, REFRESH_MS);
    return () => clearInterval(timer);
  }, [load]);

  const run = (work: Promise<ScienceView>) => {
    setBusy(true);
    setError(null);
    setSaved(false);
    work
      .then((v) => {
        setView(v);
        setDraft(null);
        setSaved(true);
      })
      .catch((e: unknown) => setError(message(e)))
      .finally(() => setBusy(false));
  };

  if (!view) {
    return (
      <Page title="Science" subtitle={SCIENCE_NOTICE} scene={{ kind: "haze" }}>
        {error ? <ErrorNote error={error} /> : <Loading />}
      </Page>
    );
  }
  const s = draft ?? view.settings;
  const change = (patch: Partial<ScienceSettings>) => setDraft({ ...s, ...patch });
  const on = view.settings.enabled;
  const consented = view.settings.consent === view.consent_version || agreed;
  const number = (text: string) => (text === "" ? 0 : Math.trunc(Number(text)));

  return (
    <Page title="Science" subtitle={SCIENCE_NOTICE} scene={{ kind: "haze" }}>
      {error ? <ErrorNote error={error} /> : null}
      <Status view={view} />
      {/* The app has no way to open a browser: the address is shown and copied. */}
      <Card title="Discovery Explorer" description="The scientific results of the project: public, read only, no account needed.">
        <div className="dk-row">
          <code>{SCIENCE_EXPLORER_URL}</code>
          <Button variant="ghost" onClick={() => void navigator.clipboard.writeText(SCIENCE_EXPLORER_URL).then(() => setCopied(true), () => undefined)}>
            {copied ? "Copied" : "Copy the address"}
          </Button>
        </div>
      </Card>
      <Card title={on ? "You are taking part" : "Take part"} testId="science-consent">
        <p>{view.consent_text}</p>
        {view.settings.consent === view.consent_version ? null : (
          <label className="dk-row">
            <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} />
            <span>I have read this and I want to take part.</span>
          </label>
        )}
        <div className="dk-row">
          {on ? (
            <Button variant="secondary" loading={busy} onClick={() => run(commands.saveScience({ ...view.settings, enabled: false }))}>
              Turn scientific computing off
            </Button>
          ) : (
            <Button variant="primary" loading={busy} disabled={!consented} onClick={() => run(commands.saveScience({ ...s, enabled: true, consent: view.consent_version }))}>
              Turn scientific computing on
            </Button>
          )}
        </div>
      </Card>
      <Card title="What it may use" description="Mining comes first: science takes only the processor cores mining leaves free, at the lowest priority, and never the graphics card while it mines.">
        <div className="dk-grid-3">
          <Input label="Processor threads" hint={`0 to ${view.cores}. 0 keeps the processor out.`} type="number" min={0} max={view.cores} value={s.cpu_threads} onChange={(e) => change({ cpu_threads: number(e.target.value) })} />
          <Input label="Processor time share (%)" hint="10 to 100" type="number" min={10} max={100} value={s.cpu_percent} onChange={(e) => change({ cpu_percent: number(e.target.value) })} />
          <Input label="Memory limit (MB)" hint="64 to 4096, for data and graphics memory" type="number" min={64} max={4096} value={s.memory_mb} onChange={(e) => change({ memory_mb: number(e.target.value) })} />
          <Switch label="Use the NVIDIA graphics card" checked={s.gpu} disabled={!view.gpu_available && !s.gpu} onChange={(e) => change({ gpu: e.target.checked })} description={view.gpu_available ? "Only while the card is not mining." : "No card this program can use was found."} />
          <Input label="Graphics card time share (%)" hint="10 to 100" type="number" min={10} max={100} value={s.gpu_percent} onChange={(e) => change({ gpu_percent: number(e.target.value) })} />
          <Input label="Network limit (MB a day)" hint="10 to 100000" type="number" min={10} max={100000} value={s.network_mb_per_day} onChange={(e) => change({ network_mb_per_day: number(e.target.value) })} />
        </div>
        <details>
          <summary>Server addresses</summary>
          <div className="dk-grid-3">
            <Input label="Science server" hint={`Leave empty for ${view.official_hub}`} value={s.hub_url} onChange={(e) => change({ hub_url: e.target.value })} />
            <Input label="Discovery Explorer" hint="Optional: adds a link to your statistics" value={s.explorer_url} onChange={(e) => change({ explorer_url: e.target.value })} />
          </div>
        </details>
        <div className="dk-row">
          <Button variant="primary" loading={busy} disabled={!draft} onClick={() => run(commands.saveScience(s))}>
            Save the limits
          </Button>
          {saved ? <Saved>Saved</Saved> : null}
        </div>
      </Card>
      <Contributions view={view} />
      <Everyone view={view} />
      <Recent view={view} />
      {!on && (view.history.entries.length > 0 || view.identifiers.length > 0) ? (
        <Card title="Delete what science kept here" description="History, server identifiers and downloaded data files. Your wallet and mining are not touched.">
          <div>
            <Button variant="ghost" loading={busy} onClick={() => run(commands.forgetScience())}>
              Delete the science history
            </Button>
          </div>
        </Card>
      ) : null}
    </Page>
  );
}
