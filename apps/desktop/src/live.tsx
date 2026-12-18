// The live data of the app, polled once for every screen: miner status (1 s), health (5 s), devices (3 s) and earnings (30 s).
// One place derives the status (running, paused, needs attention) and notices the block that was just found.
import { type ReactNode, createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";

import { type Devices, type EarningsData, type Health, type MinerStatus, type State, commands, message } from "./commands.ts";
import { type BlockEvent, type Prefs, PREFS_KEY, detectBlock, parsePrefs } from "./celebration.ts";
import { type Sample, pushSample } from "./heartbeat.ts";
import { useOnline, usePoll } from "./hooks.ts";
import { type Status, deriveStatus } from "./status.ts";
import { tableInfo } from "./table-view.ts";

export interface Live {
  state: State;
  setState: (s: State) => void;
  miner: MinerStatus;
  samples: Sample[];
  health: Health | null;
  devices: Devices | null;
  earnings: EarningsData | null;
  earningsError: string | null;
  reloadEarnings: () => void;
  online: boolean;
  /** The app could not reach its mining core for a while. */
  coreError: string | null;
  status: Status;
  hasPayout: boolean;
  /** Start or stop mining. */
  toggleMining: () => void;
  busy: boolean;
  actionError: string | null;
  clearActionError: () => void;
  block: BlockEvent | null;
  dismissBlock: () => void;
  prefs: Prefs;
  setPrefs: (p: Prefs) => void;
}

const Ctx = createContext<Live | null>(null);

export function useLive(): Live {
  const v = useContext(Ctx);
  if (!v) throw new Error("useLive outside LiveProvider");
  return v;
}

const loadMiner = () => commands.minerStatus();
const loadHealth = () => commands.health();
const loadDevices = () => commands.devices();
const loadEarnings = () => commands.earnings();

function storedPrefs(): Prefs {
  try {
    return parsePrefs(localStorage.getItem(PREFS_KEY));
  } catch {
    return parsePrefs(null);
  }
}

export function LiveProvider({ state, setState, children }: { state: State; setState: (s: State) => void; children: ReactNode }) {
  const online = useOnline();
  const minerPoll = usePoll(loadMiner, 1_000);
  const health = usePoll(loadHealth, 5_000);
  const devices = usePoll(loadDevices, 3_000);
  const earnings = usePoll(loadEarnings, 30_000);
  const miner = minerPoll.data ?? state.miner;

  // The heartbeat's samples: one per reading while the miner runs; a stop starts a fresh trace next time.
  const [samples, setSamples] = useState<Sample[]>([]);
  const lastUpdate = useRef<number | null>(null);
  useEffect(() => {
    if (minerPoll.updated === null || minerPoll.updated === lastUpdate.current) return;
    lastUpdate.current = minerPoll.updated;
    const m = minerPoll.data;
    if (!m) return;
    setSamples((buf) => (m.running ? pushSample(buf, { t: performance.now(), rate: m.attempts_per_second, shares: m.shares }) : buf.length ? [] : buf));
  }, [minerPoll.updated, minerPoll.data]);

  // A block found while the app is open: the first reading is the baseline, later increases are celebrated.
  const [block, setBlock] = useState<BlockEvent | null>(null);
  const seen = useRef<number | null>(null);
  useEffect(() => {
    if (!minerPoll.data) return;
    const found = detectBlock(seen.current, minerPoll.data);
    seen.current = minerPoll.data.blocks;
    if (found) setBlock(found);
  }, [minerPoll.data]);

  const [prefs, setPrefsState] = useState<Prefs>(storedPrefs);
  const setPrefs = useCallback((p: Prefs) => {
    setPrefsState(p);
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(p));
    } catch {
      /* private mode: the choice lasts until the window closes */
    }
  }, []);

  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const running = miner.running;
  const toggleMining = useCallback(() => {
    setBusy(true);
    setActionError(null);
    (running ? commands.stopMiner() : commands.startMiner())
      .then((s) => {
        setState(s);
        void minerPoll.reload();
      })
      .catch((e: unknown) => setActionError(message(e)))
      .finally(() => setBusy(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [running, setState, minerPoll.reload]);

  const hasPayout = Boolean(state.wallet.address || state.wallet.payout_only || state.config.wallet_address || state.config.payout_address);
  const table = tableInfo(miner.table);
  const status = useMemo(
    () =>
      deriveStatus({
        hasPayout,
        miner,
        health: health.data,
        online,
        pausedForHeat: devices.data?.paused_for_heat ?? false,
        tableName: table?.name ?? null,
        network: state.config.network,
      }),
    [hasPayout, miner, health.data, online, devices.data?.paused_for_heat, table?.name, state.config.network],
  );

  const value: Live = {
    state,
    setState,
    miner,
    samples,
    health: health.data,
    devices: devices.data,
    earnings: earnings.data,
    earningsError: earnings.error,
    reloadEarnings: () => void earnings.reload(),
    online,
    coreError: minerPoll.error,
    status,
    hasPayout,
    toggleMining,
    busy,
    actionError,
    clearActionError: () => setActionError(null),
    block,
    dismissBlock: () => setBlock(null),
    prefs,
    setPrefs,
  };
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}
