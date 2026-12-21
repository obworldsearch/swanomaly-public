// Devices (§17.3): the processor and every graphics card with their readings, which engine mines each table, the power profile, the
// temperature limits, and a short benchmark. The dashboard shows the same devices as cards; this is where they are set up.
import { useState } from "react";

import { t } from "@swanomaly/i18n";
import { hashrate } from "@swanomaly/ui";
import { Badge, Button, Input, Switch } from "@swanomaly/ui/components";

import { type DeviceSettings, type Devices, type GpuInfo, type State, commands, message } from "./commands.ts";
import { GPU_MISSING, cpuHealth, gpuHealth, threadsText } from "./devices-view.ts";
import { EngineCallout } from "./EngineCallout.tsx";
import { engineBadge } from "./engine-view.ts";
import { Glyph } from "./glyphs.tsx";
import { LAUNCH_TABLES } from "./launch-tables.ts";
import { useLive } from "./live.tsx";
import { PowerChoice } from "./Onboarding.tsx";
import { tableInfo } from "./table-view.ts";
import { Card, ErrorNote, Figure, Loading, Note, Page, Saved } from "./ui.tsx";

type Props = { state: State; onState: (s: State) => void };

function Reading({ label, v, unit }: { label: string; v: number | null; unit: string }) {
  return <Figure label={label} value={v === null ? null : `${Math.round(v)}`} unit={v === null ? undefined : unit} />;
}

function GpuSettings({ g, settings, onChange, running }: { g: GpuInfo; settings: DeviceSettings; onChange: (s: DeviceSettings) => void; running: boolean }) {
  const L = useLive();
  const health = gpuHealth(g, { enabled: settings.gpu_enabled, mining: running, limitC: settings.gpu_temp_limit_c, engine: L.engine });
  return (
    <Card as="article">
      <div className="dk-device__head">
        <span className="dk-device__icon" aria-hidden="true">
          <Glyph name="gpu" size={20} />
        </span>
        <div className="dk-device__names">
          <p className="dk-device__kind">{t("desktop.devices.gpu")} · {g.vendor}</p>
          <h2 className="dk-device__name">{g.name}</h2>
        </div>
        <Badge tone={health.tone === "live" ? "live" : health.tone} dot>
          {health.label}
        </Badge>
      </div>
      <dl className="dk-figs dk-figs--six">
        <Reading label={t("desktop.devices.temperature")} v={g.temperature_c} unit="°C" />
        <Reading label={t("desktop.devices.power")} v={g.power_w} unit="W" />
        <Reading label={t("desktop.devices.fan")} v={g.fan_percent} unit="%" />
        <Reading label={t("desktop.devices.load")} v={g.utilization_percent} unit="%" />
        <Reading label={t("desktop.devices.memory")} v={g.memory_mb} unit="MB" />
        <Figure label={t("desktop.devices.driver")} value={g.driver} />
      </dl>
      <Note icon="info">{health.detail}</Note>
      <div className="dk-grid-3">
        <Switch
          label="Use this device"
          checked={settings.gpu_enabled}
          disabled={settings.gpu_enabled && !settings.cpu_enabled}
          onChange={(e) => onChange({ ...settings, gpu_enabled: e.target.checked })}
          description={settings.gpu_enabled && !settings.cpu_enabled ? "The processor is off: switch it back on to turn the card off." : undefined}
        />
        <Input
          label={t("desktop.devices.powerLimit")}
          hint="Optional. Leave it empty to keep the card's own limit."
          type="number"
          min={30}
          max={600}
          value={settings.gpu_power_limit_w ?? ""}
          onChange={(e) => onChange({ ...settings, gpu_power_limit_w: e.target.value === "" ? null : Number(e.target.value) })}
        />
        <Input label={t("desktop.devices.tempLimit")} type="number" min={50} max={95} value={settings.gpu_temp_limit_c} onChange={(e) => onChange({ ...settings, gpu_temp_limit_c: Number(e.target.value) })} />
      </div>
    </Card>
  );
}

/** Which engine mines each of the tables, as far as the miner has said in its log: the answer to "why is my card not working". */
function EngineTable() {
  const L = useLive();
  const net = L.state.config.network;
  const ids = net === "mainnet" ? LAUNCH_TABLES.map((x) => x.id) : [...L.engines.keys()];
  const mined = L.miner.running && L.miner.table ? L.miner.table[0] : null;
  return (
    <Card title="Engine of each table" description="The miner picks, for every table, the fastest engine in its signed package that fits this computer: the graphics card or the processor. It writes its choice to the log when the table is first drawn.">
      <EngineCallout view={L.engine} testId="engine-devices" />
      {ids.length ? (
        <ul className="dk-engines" aria-label="Engine of each table">
          {ids.map((id) => {
            const info = tableInfo([id, 1]);
            const e = L.engines.get(id);
            const b = engineBadge(e?.kind);
            return (
              <li key={id} data-current={mined === id || undefined}>
                <span className="dk-engines__name">
                  {info?.launch ? info.launch.code : `Table ${id}`} <span className="dk-engines__desc">{info?.name}</span>
                </span>
                <Badge tone={b.tone === "live" ? "live" : b.tone === "warning" ? "warning" : "neutral"}>{b.text}</Badge>
              </li>
            );
          })}
        </ul>
      ) : null}
      <p className="dk-muted">A table is only listed as "Not seen yet" until the miner has been given it by the node.{net === "mainnet" ? " Each of the seven launch tables is drawn one block in seven." : ""}</p>
    </Card>
  );
}

function Benchmark() {
  const [result, setResult] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  return (
    <Card title="Benchmark" description="Ten seconds of real attempts on the built-in reference engine, to see what this computer's processor does now. It does not measure the graphics card.">
      <div className="dk-row">
        <Button
          variant="secondary"
          loading={busy}
          onClick={() => {
            setBusy(true);
            setError(null);
            commands
              .benchmark(10)
              .then((r) => setResult(`${hashrate(r.attempts_per_second)} on the reference engine with ${r.threads} threads`))
              .catch((e: unknown) => setError(message(e)))
              .finally(() => setBusy(false));
          }}
        >
          {busy ? t("desktop.devices.benchmarkRunning") : t("desktop.devices.benchmarkRun")}
        </Button>
        {result ? (
          <p role="status" className="tabular">
            {result}
          </p>
        ) : null}
      </div>
      {error ? <ErrorNote error={error} /> : null}
    </Card>
  );
}

export function DevicesScreen({ state, onState }: Props) {
  const L = useLive();
  const data: Devices | null = L.devices;
  const [draft, setDraft] = useState<DeviceSettings | null>(null);
  const [saved, setSaved] = useState(false);
  const [saveError, setSaveError] = useState<unknown>(null);
  const settings = draft ?? data?.settings ?? null;
  const change = (s: DeviceSettings) => {
    setDraft(s);
    setSaved(false);
  };
  const save = () => {
    if (!settings) return;
    commands
      .saveDevices(settings)
      .then(() => {
        setDraft(null);
        setSaved(true);
        setSaveError(null);
      })
      .catch((e: unknown) => setSaveError(message(e)));
  };
  if (!data || !settings) {
    return (
      <Page title={t("desktop.devices.title")} subtitle={t("desktop.devices.intro")}>
        <Loading label={t("common.loading")} height={240} />
      </Page>
    );
  }
  const cpu = data.cpu;
  const health = cpuHealth({ mining: data.mining, pausedForHeat: data.paused_for_heat, temperatureC: cpu.temperature_c, limitC: settings.cpu_temp_limit_c });
  return (
    <Page title={t("desktop.devices.title")} subtitle={t("desktop.devices.intro")}>
      <EngineTable />
      <Card as="article">
        <div className="dk-device__head">
          <span className="dk-device__icon" aria-hidden="true">
            <Glyph name="pulse" size={20} />
          </span>
          <div className="dk-device__names">
            <p className="dk-device__kind">
              {t("desktop.devices.cpu")} · {threadsText(cpu)} mining
            </p>
            <h2 className="dk-device__name">{cpu.name}</h2>
          </div>
          <Badge tone={health.tone === "live" ? "live" : health.tone} icon={health.tone === "warning" ? "alert" : undefined} dot={health.tone !== "warning"}>
            {health.label}
          </Badge>
        </div>
        <dl className="dk-figs">
          <Figure label={t("desktop.devices.rate")} value={data.mining ? hashrate(cpu.attempts_per_second) : null} />
          <Reading label={t("desktop.devices.temperature")} v={cpu.temperature_c} unit="°C" />
          <Figure label="Threads" value={`${cpu.threads}`} unit={`of ${cpu.cores}`} />
        </dl>
        <Note icon={health.tone === "warning" ? "alert" : "info"} tone={health.tone === "warning" ? "warning" : "neutral"}>
          {health.detail}
        </Note>
        <div className="dk-split">
          <div className="dk-stack">
            <h3 className="dk-sub-title">{t("desktop.devices.intensity")}</h3>
            <PowerChoice value={state.config.power} cores={state.cores} onChange={(power) => void commands.saveConfig({ ...state.config, power }).then(onState)} />
            <p className="dk-muted">{t("desktop.devices.intensityHint")} Applies the next time mining starts.</p>
          </div>
          <Input label={t("desktop.devices.tempLimit")} hint={t("desktop.devices.tempLimitHint")} type="number" min={50} max={100} value={settings.cpu_temp_limit_c} onChange={(e) => change({ ...settings, cpu_temp_limit_c: Number(e.target.value) })} />
        </div>
        <Switch
          label="Use the processor"
          checked={settings.cpu_enabled}
          disabled={settings.cpu_enabled && !(settings.gpu_enabled && data.gpus.length > 0)}
          onChange={(e) => change({ ...settings, cpu_enabled: e.target.checked })}
          description={
            settings.cpu_enabled && !(settings.gpu_enabled && data.gpus.length > 0)
              ? "To mine on the graphics card alone, switch the card on first."
              : "Turn off to mine on the graphics card alone. A table the card has no engine for is then not mined. Applies the next time mining starts."
          }
        />
      </Card>
      {data.gpus.length ? (
        data.gpus.map((g) => <GpuSettings key={g.name} g={g} settings={settings} onChange={change} running={data.mining} />)
      ) : (
        <Card as="article" title={t("desktop.devices.gpu")}>
          <Note icon="info" testId="gpu-missing">
            {GPU_MISSING.detail}
          </Note>
        </Card>
      )}
      <div className="dk-row">
        <Button variant="primary" onClick={save} disabled={!draft}>
          {t("desktop.devices.save")}
        </Button>
        {saved ? <Saved>{t("desktop.devices.saved")}</Saved> : null}
      </div>
      {saveError ? <ErrorNote error={saveError} /> : null}
      <Benchmark />
    </Page>
  );
}
