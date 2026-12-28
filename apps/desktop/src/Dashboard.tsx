// The dashboard, the daily screen: the state of the miner in one look (hashrate heartbeat, the table being mined among the mined tables, shares,
// blocks, earnings), the AI model of the mined table, the engine in use, and one card per device. A figure that is not known is a dash,
// never a 0.
import { useMemo } from "react";

import { ago } from "@swanomaly/ui";
import { Badge, Button, Hash, Icon, LiveIndicator, StatTile, Switch, formatAmount } from "@swanomaly/ui/components";

import { type SceneSpec, Stage, simOf } from "@swanomaly/ui/stage";

import { AiTeaser } from "./AI.tsx";
import { TableRibbon } from "./ai-parts.tsx";
import { type Devices, commands } from "./commands.ts";
import { type DeviceHealth, cpuHealth, gpuHealth, threadsText, cardOn, deviceRate, nvidiaIndexes, withCard } from "./devices-view.ts";
import { summarise } from "./earnings-view.ts";
import { EngineCallout } from "./EngineCallout.tsx";
import { Glyph } from "./glyphs.tsx";
import { Heartbeat } from "./Heartbeat.tsx";
import { currentRate } from "./heartbeat.ts";
import { useLive } from "./live.tsx";
import { type Screen } from "./status.ts";
import { MINED_COUNT } from "./launch-tables.ts";
import { tableSet } from "./table-set.ts";
import { familyColor, tableInfo } from "./table-view.ts";
import { ErrorNote, Figure } from "./ui.tsx";

const dash = null;

/** What stands behind the figures: the simulation being mined, the rare-event curve while the miner rests, dust for a table without a picture. */
function heroScene(running: boolean, tableId: number | null): { scene: SceneSpec; key: string } {
  if (!running) return { scene: { kind: "bell" }, key: "bell" };
  const sim = tableId === null ? null : simOf(tableId);
  return sim && sim.kind !== null ? { scene: { kind: "sim", sim: sim.kind, group: sim.group }, key: `sim:${tableId}` } : { scene: { kind: "haze" }, key: "haze" };
}

function Hero({ go }: { go: (s: Screen) => void }) {
  const L = useLive();
  const { status: s, miner: m } = L;
  const running = m.running;
  const rate = currentRate(running, m.attempts_per_second, m.mining_table);
  const info = tableInfo(m.table);
  const showStart = !running && s.kind !== "no-payout";
  const net = L.state.config.network;
  const tables = tableSet(net, L.ai);
  const fam = info?.family ? familyColor(info.family.group) : undefined;
  const { scene, key } = heroScene(running, m.table ? m.table[0] : null);
  return (
    <section className="dk-hero" data-tone={s.tone} aria-labelledby="dk-status-title" style={fam ? { ["--fam" as string]: fam } : undefined}>
      <Stage scene={scene} sceneKey={key} size="short" className="dk-hero__stage">
        <header className="dk-hero__top">
          <div>
            <h1 className="dk-hero__page" tabIndex={-1} data-page-title="">
              Dashboard
            </h1>
            <p className="dk-hero__on">{`Miner on ${net}${L.state.config.pool ? ", mining for a pool" : ", mining solo"}.`}</p>
          </div>
          <div className="dk-hero__badges">
            {s.kind === "running" ? <LiveIndicator state="live" label={s.label} /> : <Badge tone={s.tone === "live" ? "live" : s.tone} icon={s.attention ? (s.tone === "danger" ? "x-circle" : "alert") : undefined} dot={!s.attention}>{s.label}</Badge>}
            <Badge mono>{net}</Badge>
          </div>
        </header>
        <div className="dk-hero__status">
          <h2 className="dk-hero__title" id="dk-status-title" data-testid="status-title">
            {s.headline}
          </h2>
          <p className="dk-hero__detail" data-testid="status-detail">
            {s.detail}
          </p>
          {info && running ? (
            <p className="dk-hero__meta">
              <span className="dk-dot" style={{ background: fam }} aria-hidden="true" />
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
            {s.action?.kind === "open" ? (
              <Button variant="secondary" onClick={() => go((s.action as { screen: Screen }).screen)} iconEnd="arrow-right">
                {s.action.label}
              </Button>
            ) : null}
          </div>
          {L.actionError ? <ErrorNote error={L.actionError} /> : null}
        </div>
        {running ? <Heartbeat samples={L.samples} running={running} rate={rate} sharesTotal={m.shares} /> : null}
      </Stage>
      {tables.length ? (
        <div className="dk-hero__ribbon">
          <p className="dk-hero__ribbon-cap">{net === "mainnet" ? `Every block draws one of these ${MINED_COUNT} simulations, each as likely as the others.` : "The tables of this network"}</p>
          <TableRibbon tables={tables} current={running && m.table ? m.table[0] : null} label={net === "mainnet" ? `The ${MINED_COUNT} launch tables` : "The tables of this network"} />
        </div>
      ) : null}
    </section>
  );
}

function Tiles() {
  const L = useLive();
  const m = L.miner;
  const sum = useMemo(() => summarise(L.earnings, Math.floor(Date.now() / 1000)), [L.earnings]);
  const ratio = m.shares > 0 ? Math.round((m.shares_verified / m.shares) * 100) : null;
  return (
    <div className="dk-tiles" role="list" aria-label="Session figures">
      <div role="listitem">
        <StatTile
          size="lg"
          label="Shares accepted"
          value={m.running || m.shares > 0 ? m.shares_verified.toLocaleString("en-US") : null}
          unit={m.running || m.shares > 0 ? `of ${m.shares.toLocaleString("en-US")} sent` : undefined}
          aside={ratio !== null ? <Badge tone={ratio >= 90 ? "success" : "neutral"}>{ratio}%</Badge> : undefined}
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
        <StatTile size="lg" label="Attempts" value={m.running || m.attempts > 0 ? m.attempts.toLocaleString("en-US") : null} unit={m.running || m.attempts > 0 ? "this session" : undefined} />
      </div>
    </div>
  );
}

function TableCard() {
  const L = useLive();
  const m = L.miner;
  const info = tableInfo(m.table);
  return (
    <section className="dk-card dk-table" aria-labelledby="dk-table-title" style={info?.family ? { ["--fam" as string]: familyColor(info.family.group) } : undefined} data-has-family={info?.family ? true : undefined}>
      <div className="dk-card__head">
        <div className="dk-card__titles">
          <h2 className="dk-card__title" id="dk-table-title">
            Table being mined
          </h2>
          <p className="dk-card__desc">Every block draws one simulation, and every miner runs that one.</p>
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
          {info.launch && L.state.config.network === "mainnet" ? <p className="dk-table__learns">Its AI model learns {info.launch.learns}.</p> : null}
          <dl className="dk-figs">
            <Figure label="Drawn for block" value={m.height === null ? dash : m.height.toLocaleString("en-US")} />
            <Figure label="Difficulty" value={m.difficulty_bits === null ? dash : bits(m.difficulty_bits)} unit="bits" />
          </dl>
        </>
      ) : (
        <p className="dk-table__empty">{m.running ? "Waiting for the node to draw the table." : "The table appears when mining starts."}</p>
      )}
      <EngineCallout view={L.engine} />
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

function rateText(v: number): string {
  const [figure, unit] = (v >= 1000 ? `${(v / 1000).toLocaleString("en-US", { maximumFractionDigits: 2 })} kH/s` : `${Math.round(v).toLocaleString("en-US")} H/s`).split(" ");
  return `${figure} ${unit}`;
}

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
        <Figure label="Hashrate" value={cpuOn && m.running && deviceRate(devices?.device_rates, "cpu") !== null ? rateText(deviceRate(devices?.device_rates, "cpu") ?? 0) : dash} />
        <Figure label="Temperature" value={celsius(cpu?.temperature_c ?? null)} unit="°C" />
        <Figure label="Threads" value={cpu ? `${cpu.threads}` : dash} unit={cpu ? `of ${cpu.cores}` : undefined} />
      </dl>
      <p className="dk-note" data-tone={health.tone === "warning" || !cpuOn ? "warning" : "neutral"}>
        <Icon name={health.tone === "warning" || !cpuOn ? "alert" : "info"} size={16} />
        <span>{cpuOn ? health.detail : "Processor mining is off: the graphics card mines alone. A table the card has no engine for is not mined, so this computer may find fewer blocks."}</span>
      </p>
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
        {cpu ? <span className="dk-device__aside">{threadsText(cpu)}</span> : null}
      </div>
    </article>
  );
}

function GpuCard({ g, index, cards, devices }: { g: Devices["gpus"][number]; index: number | null; cards: number; devices: Devices }) {
  const L = useLive();
  const s = devices.settings;
  const used = index !== null && cardOn(s, index);
  const rate = index === null || !L.miner.running ? null : deviceRate(devices.device_rates, `gpu${index}`);
  const health = gpuHealth(g, { enabled: used, mining: L.miner.running, limitC: s.gpu_temp_limit_c, engine: L.engine });
  const toggle = (on: boolean) => index !== null && void commands.saveDevices(withCard(s, index, on, cards));
  return (
    <article className="dk-card dk-device" data-state={health.state} aria-label={`Graphics card ${g.name}`}>
      <DeviceHead icon="gpu" name={g.name} kind="Graphics card" health={health} />
      <dl className="dk-figs">
        <Figure label="Hashrate" value={rate === null ? dash : rateText(rate)} />
        <Figure label="Load" value={g.utilization_percent === null ? dash : `${Math.round(g.utilization_percent)}`} unit="%" />
        <Figure label="Temperature" value={celsius(g.temperature_c)} unit="°C" />
        <Figure label="Power" value={g.power_w === null ? dash : `${Math.round(g.power_w)}`} unit="W" />
      </dl>
      <p className="dk-note" data-tone="neutral">
        <Icon name="info" size={16} />
        <span>{health.detail}</span>
      </p>
      <div className="dk-device__foot">
        <Switch
          label="Use this card"
          checked={used}
          disabled={index === null}
          onChange={(e) => toggle(e.target.checked)}
          description={index === null ? "Only NVIDIA cards can mine." : L.miner.running ? "Applies at the next start." : undefined}
        />
      </div>
    </article>
  );
}

function GpuMissingCard() {
  return (
    <article className="dk-card dk-device" data-state="missing" aria-label="Graphics card">
      <div className="dk-device__head">
        <span className="dk-device__icon" aria-hidden="true">
          <Glyph name="gpu" size={20} />
        </span>
        <div className="dk-device__names">
          <p className="dk-device__kind">Graphics card</p>
          <h3 className="dk-device__name">None found</h3>
        </div>
        <Badge>Processor only</Badge>
      </div>
      <p className="dk-note" data-tone="neutral" data-testid="gpu-missing">
        <Icon name="info" size={16} />
        <span>No graphics card was found, so mining runs on the processor alone: shares and blocks count the same. NVIDIA cards are detected through their driver (nvidia-smi).</span>
      </p>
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
      {devices.gpus.length ? (
        devices.gpus.map((g, i) => {
          const indexes = nvidiaIndexes(devices.gpus);
          return <GpuCard key={`${g.name}-${i}`} g={g} index={indexes[i] ?? null} cards={indexes.filter((n) => n !== null).length} devices={devices} />;
        })
      ) : (
        <GpuMissingCard />
      )}
    </div>
  );
}

export function Dashboard({ go }: { go: (s: Screen) => void }) {
  const L = useLive();
  const m = L.miner;
  return (
    <div className="dk-page">
      {L.coreError ? (
        <div className="dk-attention">
          <ErrorNote error={`The app lost contact with its mining core: ${L.coreError}`} tone="warning" />
        </div>
      ) : null}
      <Hero go={go} />
      <div className="dk-body">
      <Tiles />
      <div className="dk-lower">
        <TableCard />
        <AiTeaser go={go} />
      </div>
      <div className="dk-lower__devices">
        <div className="dk-section-head">
          <h2 className="dk-section-title">Devices</h2>
          <Button variant="ghost" size="sm" iconEnd="chevron-right" onClick={() => go("Devices")}>
            Device settings
          </Button>
        </div>
        <Devices_ devices={L.devices} />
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
      </div>
    </div>
  );
}
