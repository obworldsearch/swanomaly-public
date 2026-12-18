// The dashboard, the daily screen: status at a glance, the hashrate heartbeat, shares, blocks and earnings, the table being
// mined with its family colour, and one card per device.
import { useMemo } from "react";

import { FAMILIES, ago } from "@swanomaly/ui";
import { Badge, Button, Hash, Icon, LiveIndicator, StatTile, Switch, formatAmount } from "@swanomaly/ui/components";

import { type Devices, commands } from "./commands.ts";
import { GPU_MISSING, cpuHealth, gpuHealth, threadsText, type DeviceHealth } from "./devices-view.ts";
import { summarise } from "./earnings-view.ts";
import { Glyph } from "./glyphs.tsx";
import { Heartbeat } from "./Heartbeat.tsx";
import { currentRate } from "./heartbeat.ts";
import { useLive } from "./live.tsx";
import { type Screen } from "./status.ts";
import { GROUPS, familyColor, tableInfo } from "./table-view.ts";
import { ErrorNote, Figure, Note, Page } from "./ui.tsx";

const dash = null;

/** Primary action of the status: start, stop, or go to the screen that fixes the problem. */
function StatusAction({ go }: { go: (s: Screen) => void }) {
  const L = useLive();
  const a = L.status.action;
  if (!a) return null;
  if (a.kind === "open") {
    return (
      <Button variant="secondary" onClick={() => go(a.screen)} iconEnd="arrow-right">
        {a.label}
      </Button>
    );
  }
  return null;
}

function Hero({ go }: { go: (s: Screen) => void }) {
  const L = useLive();
  const { status: s, miner: m } = L;
  const running = m.running;
  const rate = currentRate(running, m.attempts_per_second);
  const info = tableInfo(m.table);
  const showStart = !running && s.kind !== "no-payout";
  return (
    <section className="dk-hero" data-live={(running && s.kind === "running") || undefined} data-tone={s.tone} aria-labelledby="dk-status-title">
      <div className="dk-hero__grid">
        <div className="dk-hero__status">
          <div className="dk-hero__badges">
            {s.kind === "running" ? <LiveIndicator state="live" label={s.label} /> : <Badge tone={s.tone === "live" ? "live" : s.tone} icon={s.attention ? (s.tone === "danger" ? "x-circle" : "alert") : undefined} dot={!s.attention}>{s.label}</Badge>}
            <Badge mono>{L.state.config.network}</Badge>
          </div>
          <h2 className="dk-hero__title" id="dk-status-title" data-testid="status-title">
            {s.headline}
          </h2>
          <p className="dk-hero__detail" data-testid="status-detail">
            {s.detail}
          </p>
          {info && running ? (
            <p className="dk-hero__meta">
              <span className="dk-dot" style={{ background: info.family ? familyColor(info.family.group) : undefined }} aria-hidden="true" />
              {info.code} · version {info.version}
            </p>
          ) : null}
          <div className="dk-hero__actions">
            {running ? (
              <Button variant="secondary" size="lg" loading={L.busy} onClick={L.toggleMining} data-testid="start-stop">
                <span className="dk-btn-inner">
                  <Glyph name="stop" size={16} /> Stop mining
                </span>
              </Button>
            ) : showStart ? (
              <Button variant="primary" size="lg" loading={L.busy} onClick={L.toggleMining} data-testid="start-stop">
                <span className="dk-btn-inner">
                  <Glyph name="play" size={16} /> Start mining
                </span>
              </Button>
            ) : null}
            <StatusAction go={go} />
          </div>
          {L.actionError ? <ErrorNote error={L.actionError} /> : null}
        </div>
        <div className="dk-hero__beat">
          <Heartbeat samples={L.samples} running={running} rate={rate} sharesTotal={m.shares} />
        </div>
      </div>
    </section>
  );
}

function Tiles() {
  const L = useLive();
  const m = L.miner;
  const sum = useMemo(() => summarise(L.earnings, Math.floor(Date.now() / 1000)), [L.earnings]);
  return (
    <div className="dk-tiles" role="list" aria-label="Session figures">
      <div role="listitem">
        <StatTile
          size="lg"
          label="Shares accepted"
          value={m.running || m.shares > 0 ? m.shares_verified.toLocaleString("en-US") : null}
          unit={m.running || m.shares > 0 ? `of ${m.shares.toLocaleString("en-US")} sent` : undefined}
          data-testid="shares"
        />
      </div>
      <div role="listitem">
        <StatTile size="lg" label="Blocks found" value={m.blocks.toLocaleString("en-US")} unit="this session" data-testid="blocks-tile" aside={m.blocks > 0 ? <Badge tone="success" icon="check-circle">Found</Badge> : undefined} />
      </div>
      <div role="listitem">
        <StatTile
          size="lg"
          label="Earnings today"
          value={sum.today === null ? null : formatAmount(sum.today, { decimals: 4, unit: false })}
          unit={sum.today === null ? undefined : "SWNM"}
          loading={L.earnings === null && L.earningsError === null}
          data-testid="earnings-today"
        />
        {sum.today === null && L.earningsError ? <p className="dk-tile-note">Could not be read. Check the connection.</p> : null}
      </div>
      <div role="listitem">
        <StatTile size="lg" label="Attempts" value={m.attempts.toLocaleString("en-US")} unit="this session" />
      </div>
    </div>
  );
}

function TableCard() {
  const L = useLive();
  const m = L.miner;
  const info = tableInfo(m.table);
  const active = info?.family?.group;
  return (
    <section className="dk-card dk-table" aria-labelledby="dk-table-title" style={info?.family ? { ["--fam" as string]: familyColor(info.family.group) } : undefined} data-has-family={info?.family ? true : undefined}>
      <div className="dk-card__head">
        <div className="dk-card__titles">
          <h2 className="dk-card__title" id="dk-table-title">
            Current table
          </h2>
          <p className="dk-card__desc">Every block draws one science table to simulate.</p>
        </div>
      </div>
      {info ? (
        <>
          <div className="dk-table__name">
            <span className="dk-table__swatch" aria-hidden="true" />
            <div>
              <p className="dk-table__family" data-testid="table-family">
                {info.name}
              </p>
              <p className="dk-table__code">
                {info.code} · v{info.version}
              </p>
            </div>
          </div>
          <dl className="dk-figs dk-figs--stack">
            <Figure label="Drawn for block" value={m.height === null ? dash : m.height.toLocaleString("en-US")} />
            <Figure label="Difficulty" value={m.difficulty_bits === null ? dash : bits(m.difficulty_bits)} unit="bits" />
            <Figure label="Engine" value={m.mining_table ? "Built in" : "None on this computer"} />
          </dl>
          {!m.mining_table ? <Note icon="info" tone="info">Tables without an engine here are left to other miners. Mining continues at the next draw.</Note> : null}
        </>
      ) : (
        <p className="dk-table__empty">{m.running ? "Waiting for the node to draw the table." : "The table appears when mining starts."}</p>
      )}
      <ul className="dk-families" aria-label="The eight science families">
        {GROUPS.map((g) => {
          const names = FAMILIES.filter((f) => f.group === g).length;
          return (
            <li key={g} data-active={active === g || undefined}>
              <span className="dk-families__dot" style={{ ["--fam" as string]: familyColor(g) }} aria-hidden="true" />
              <span className="swn-sr">
                {g} family, {names} tables{active === g ? ", current" : ""}
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** Fixed-point difficulty (1 bit = 65,536) in hundredths, with integer arithmetic like the API. */
export function bits(raw: number): string {
  const h = (BigInt(raw) * 100n) / 65_536n;
  return `${h / 100n}.${(h % 100n).toString().padStart(2, "0")}`;
}

function DeviceHead({ icon, name, kind, health }: { icon: "cpu" | "gpu"; name: string; kind: string; health: DeviceHealth }) {
  return (
    <div className="dk-device__head">
      <span className="dk-device__icon" aria-hidden="true">
        {icon === "cpu" ? <Icon name="cpu" size={20} /> : <Glyph name="gpu" size={20} />}
      </span>
      <div className="dk-device__names">
        <p className="dk-device__kind">{kind}</p>
        <h3 className="dk-device__name" title={name}>
          {name}
        </h3>
      </div>
      <Badge tone={health.tone === "live" ? "live" : health.tone} icon={health.tone === "warning" ? "alert" : undefined} dot={health.tone !== "warning"}>
        {health.label}
      </Badge>
    </div>
  );
}

const celsius = (v: number | null) => (v === null ? null : `${Math.round(v)}`);

function CpuCard({ devices }: { devices: Devices | null }) {
  const L = useLive();
  const m = L.miner;
  const cpu = devices?.cpu;
  const health = cpuHealth({ mining: m.running, pausedForHeat: devices?.paused_for_heat ?? false, temperatureC: cpu?.temperature_c ?? null, limitC: devices?.settings.cpu_temp_limit_c ?? 85 });
  const s = devices?.settings;
  const cpuOn = s?.cpu_enabled ?? true;
  // The processor can be turned off only while a card is on to mine instead.
  const canTurnOff = !!s && s.gpu_enabled && (devices?.gpus.length ?? 0) > 0;
  return (
    <article className="dk-card dk-device" data-state={health.state} aria-label={cpu ? `Processor ${cpu.name}` : "Processor"}>
      <DeviceHead icon="cpu" name={cpu?.name ?? "Processor"} kind="Processor" health={health} />
      <dl className="dk-figs">
        <Figure label="Hashrate" value={m.running && cpuOn ? rateText(m.attempts_per_second) : dash} />
        <Figure label="Temperature" value={celsius(cpu?.temperature_c ?? null)} unit="°C" />
        <Figure label="Threads" value={cpu ? `${cpu.threads}` : dash} unit={cpu ? `of ${cpu.cores}` : undefined} />
      </dl>
      <Note icon={health.tone === "warning" || !cpuOn ? "alert" : "info"} tone={health.tone === "warning" ? "warning" : "neutral"}>
        {cpuOn ? health.detail : "Processor mining is off: the graphics card mines alone. A table the card has no engine for is not mined, so the computer may find fewer blocks."}
      </Note>
      {s ? (
        <Switch
          label="Use the processor"
          checked={cpuOn}
          disabled={cpuOn && !canTurnOff}
          onChange={(e) => void commands.saveDevices({ ...s, cpu_enabled: e.target.checked })}
          description={cpuOn && !canTurnOff ? "To mine on the card alone, switch the card on first." : m.running ? "Applies at the next start." : undefined}
        />
      ) : null}
      <div className="dk-device__foot">
        <Button variant="secondary" size="sm" loading={L.busy} onClick={L.toggleMining} disabled={!L.hasPayout} aria-label={m.running ? "Stop the processor" : "Start the processor"}>
          <span className="dk-btn-inner">
            <Glyph name={m.running ? "stop" : "play"} size={16} /> {m.running ? "Stop" : "Start"}
          </span>
        </Button>
        {cpu ? <span className="dk-device__aside">{threadsText(cpu)}</span> : null}
      </div>
    </article>
  );
}

function rateText(v: number): string {
  const [figure, unit] = (v >= 1000 ? `${(v / 1000).toLocaleString("en-US", { maximumFractionDigits: 2 })} kH/s` : `${Math.round(v).toLocaleString("en-US")} H/s`).split(" ");
  return `${figure} ${unit}`;
}

function GpuCard({ g, devices }: { g: Devices["gpus"][number]; devices: Devices }) {
  const L = useLive();
  const s = devices.settings;
  const health = gpuHealth(g, { enabled: s.gpu_enabled, mining: L.miner.running, limitC: s.gpu_temp_limit_c });
  const toggle = (on: boolean) => void commands.saveDevices({ ...s, gpu_enabled: on });
  return (
    <article className="dk-card dk-device" data-state={health.state} aria-label={`Graphics card ${g.name}`}>
      <DeviceHead icon="gpu" name={g.name} kind="Graphics card" health={health} />
      <dl className="dk-figs">
        <Figure label="Load" value={g.utilization_percent === null ? dash : `${Math.round(g.utilization_percent)}`} unit="%" />
        <Figure label="Temperature" value={celsius(g.temperature_c)} unit="°C" />
        <Figure label="Power" value={g.power_w === null ? dash : `${Math.round(g.power_w)}`} unit="W" />
      </dl>
      <Note icon="info" tone="neutral">
        {health.detail}
      </Note>
      <div className="dk-device__foot">
        <Switch
          label="Use this card"
          checked={s.gpu_enabled}
          disabled={s.gpu_enabled && !s.cpu_enabled}
          onChange={(e) => toggle(e.target.checked)}
          description={s.gpu_enabled && !s.cpu_enabled ? "The processor is off: switch it back on to turn the card off." : L.miner.running ? "Applies at the next start." : undefined}
        />
      </div>
    </article>
  );
}

function GpuMissingCard() {
  return (
    <article className="dk-card dk-device" data-state="missing" aria-label="Graphics card">
      <DeviceHead icon="gpu" name="No graphics card found" kind="Graphics card" health={GPU_MISSING} />
      <Note icon="info" tone="neutral" testId="gpu-missing">
        {GPU_MISSING.detail}
      </Note>
    </article>
  );
}

function Devices_({ devices }: { devices: Devices | null }) {
  if (!devices) {
    return (
      <div className="dk-devices" role="status" aria-busy="true">
        <span className="swn-sr">Reading the devices</span>
        <span className="swn-skeleton dk-sk-device" data-shape="block" aria-hidden="true" />
        <span className="swn-skeleton dk-sk-device" data-shape="block" aria-hidden="true" />
      </div>
    );
  }
  return (
    <div className="dk-devices" data-testid="devices">
      <CpuCard devices={devices} />
      {devices.gpus.length ? devices.gpus.map((g) => <GpuCard key={g.name} g={g} devices={devices} />) : <GpuMissingCard />}
    </div>
  );
}

export function Dashboard({ go }: { go: (s: Screen) => void }) {
  const L = useLive();
  const m = L.miner;
  return (
    <Page title="Dashboard" subtitle={`Miner on ${L.state.config.network}${L.state.config.pool ? ", mining for a pool" : ", mining solo"}.`}>
      {L.coreError ? <ErrorNote error={`The app lost contact with its mining core: ${L.coreError}`} tone="warning" /> : null}
      <Hero go={go} />
      <Tiles />
      <div className="dk-lower">
        <TableCard />
        <div className="dk-lower__devices">
          <div className="dk-section-head">
            <h2 className="dk-section-title">Devices</h2>
            <Button variant="ghost" size="sm" iconEnd="chevron-right" onClick={() => go("Devices")}>
              Device settings
            </Button>
          </div>
          <Devices_ devices={L.devices} />
        </div>
      </div>
      <section className="dk-lastblock" aria-label="Last block found">
        {m.last_block_hash && m.last_block_height !== null ? (
          <>
            <Icon name="cube" size={20} />
            <p>
              Last block found{m.last_block_unix ? ` ${ago(m.last_block_unix)}` : ""}: height {m.last_block_height.toLocaleString("en-US")}.
            </p>
            <Hash value={m.last_block_hash} kind="block" />
            <Button variant="ghost" size="sm" onClick={() => go("Seals")} iconEnd="chevron-right">
              Seal collection
            </Button>
          </>
        ) : (
          <>
            <Icon name="cube" size={20} />
            <p>No block found yet in this session. Blocks are rare; shares come much more often and are paid too.</p>
          </>
        )}
      </section>
    </Page>
  );
}
