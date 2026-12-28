// Rigs and the explorer: the two screens that are not about the wallet's money. Wallet screens live in Home, Send, Receive, Activity
// and Settings.
import { type ReactNode, useCallback, useMemo, useState } from "react";
import { Text, View } from "react-native";

import { t } from "@swanomaly/i18n";
import { ago, hashrate, short, swnm } from "@swanomaly/ui";

import { api } from "./api.ts";
import { usePoll } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { pairingOffered } from "./rigs.ts";
import { Rise, WaxChip } from "./motion.tsx";
import { confirmWithBiometrics } from "./platform.ts";
import { Scanner } from "./Scanner.tsx";
import { Seals } from "./Seals.tsx";
import { LAUNCH_TABLES, countWord, tableGroup, tableLabel, tableTitle, trainingOnlyNote } from "./tables.ts";
import { DISPLAY, MONO, usePalette } from "./theme.ts";
import { Alert, Body, Button, Card, Field, H1, Segmented } from "./ui.tsx";

export type { Ctx } from "./ctx.ts";

export function Rigs({ ctx }: { ctx: Ctx }) {
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  const pair = async () => {
    setBusy(true);
    setError(null);
    try {
      await ctx.hub.pair(code, name);
      setCode("");
      setName("");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const command = async (mailbox: string, action: "start" | "stop") => {
    if (!(await confirmWithBiometrics(`${action === "start" ? "Start" : "Stop"} this rig`))) return;
    await ctx.hub.command(mailbox, action).catch((e: unknown) => setError(String(e)));
  };
  return (
    <Rise>
      <H1 scene="storm" lead="A rig mines a block by running a scientific simulation. The same block also advances the small AI model of its table; full nodes compute that step, not the rig.">Rigs</H1>
      {ctx.rigs.map((r) => (
        <Card key={r.mailbox} title={r.name}>
          <WaxChip tone={r.state === "online" ? (r.stats?.status === "stopped" ? "warn" : "live") : r.state === "refused" ? "bad" : "neutral"} label={r.state} />
          <Body testID={`rig-state-${r.mailbox}`}>
            {r.state === "online" ? "Online" : r.state === "connecting" ? "Connecting…" : r.state === "refused" ? "Key changed without notice: refused" : "Offline"}
            {r.stats ? ` · ${r.stats.status}` : ""}
          </Body>
          {r.stats ? (
            <Body testID={`rig-stats-${r.mailbox}`}>
              {hashrate(r.stats.attempts_per_second)} · {r.stats.temperatures_c.map((t) => `${t} °C`).join(", ")}
              {r.stats.alerts.length ? ` · ${r.stats.alerts.join("; ")}` : ""}
            </Body>
          ) : null}
          {r.note ? <Body muted>{r.note}</Body> : null}
          <View style={{ flexDirection: "row", gap: 8, flexWrap: "wrap" }}>
            <Button label="Start" disabled={r.state !== "online"} onPress={() => void command(r.mailbox, "start")} testID={`start-${r.mailbox}`} />
            <Button label="Stop" kind="danger" disabled={r.state !== "online"} onPress={() => void command(r.mailbox, "stop")} testID={`stop-${r.mailbox}`} />
            {r.state !== "online" ? <Button kind="secondary" label="Reconnect" onPress={() => void ctx.hub.reconnect(r.mailbox)} /> : null}
            <Button kind="secondary" label="Unpair" onPress={() => void ctx.hub.remove(r.mailbox)} />
          </View>
        </Card>
      ))}
      {!pairingOffered(ctx.network) ? (
        <Card title="Pairing is not available yet">
          <Body muted>Watching a mining computer from the phone is not part of this version: neither the desktop app nor the miner can show a pairing code yet.</Body>
        </Card>
      ) : (
      <Card title="Pair a rig">
        <Body muted>Test builds only: paste or scan the pairing code of a simulated rig. No released desktop app or miner shows one yet.</Body>
        {scanning ? (
          <Scanner
            network={ctx.network}
            accept="pairing"
            onResult={(r) => {
              if (r.kind === "pairing") setCode(r.code);
              setScanning(false);
            }}
            onCancel={() => setScanning(false)}
          />
        ) : (
          <Button kind="secondary" label={t("mobile.scan.open")} onPress={() => setScanning(true)} testID="scan-pairing" />
        )}
        <Field label="Pairing code" value={code} onChangeText={setCode} placeholder="swanomaly-pair:v1:…" testID="pair-code" />
        <Field label="Name" value={name} onChangeText={setName} placeholder="Desk rig" />
        <Button label={busy ? "Pairing…" : "Pair"} disabled={busy || !code.trim()} onPress={() => void pair()} testID="pair" />
        {error ? <Alert>{error}</Alert> : null}
      </Card>
      )}
    </Rise>
  );
}

export function Explorer({ ctx, parts }: { ctx: Ctx; parts?: ReactNode }) {
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const load = useCallback(() => a.blocks(15), [a]);
  const { data, error } = usePoll(load, 6_000);
  const loadAi = useCallback(() => a.ai(), [a]);
  const { data: ai } = usePoll(loadAi, 60_000);
  const [q, setQ] = useState("");
  const [found, setFound] = useState<string | null>(null);
  const p = usePalette();
  const lookup = async () => {
    const t = q.trim();
    try {
      if (/^\d+$/.test(t) || /^[0-9a-f]{64}$/.test(t)) {
        const b = await a.block(t);
        setFound(`Block ${b.block.height.toLocaleString("en-US")} · ${tableTitle(b.block.table_id)} · ${b.transactions.length} transactions · miner ${short(b.block.miner, 8)}`);
      } else {
        const acc = await a.account(t);
        setFound(`${short(acc.address, 10)} · ${swnm(acc.balance)}`);
      }
    } catch (e) {
      setFound(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <Rise>
      <H1 scene="chain" lead="The public chain: its blocks, its simulations, and the small AI models it trains.">Explorer</H1>
      {parts}
      <Card title="Look up">
        <Field label="Height, block hash or address" value={q} onChangeText={setQ} />
        <Button label="Look up" disabled={!q.trim()} onPress={() => void lookup()} />
        {found ? <Body testID="lookup">{found}</Body> : null}
      </Card>
      <Card title="Latest blocks">
        {error ? <Alert>{error}</Alert> : null}
        <View>
        {(data ?? []).map((b) => (
          <View key={b.hash} style={{ flexDirection: "row", alignItems: "center", gap: 12, minHeight: 52, borderBottomWidth: 1, borderBottomColor: p.hairline }}>
            <FamilyDot id={b.table_id} />
            <Text style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "500", fontSize: 18, fontVariant: ["tabular-nums"], minWidth: 58 }}>{b.height.toLocaleString("en-US")}</Text>
            <View style={{ flex: 1 }}>
              <Body small>{tableTitle(b.table_id)}</Body>
            </View>
            <Body muted small>{ago(b.timestamp)}</Body>
          </View>
        ))}
        </View>
      </Card>
      <LaunchTables models={ai?.models ?? []} />
    </Rise>
  );
}

/** Explore: the public chain (latest blocks, look-ups) and the seal collection, one switch apart. */
export function Explore({ ctx }: { ctx: Ctx }) {
  const [part, setPart] = useState<"chain" | "seals">("chain");
  const parts = <Segmented<"chain" | "seals"> label="Explore" value={part} onChange={setPart} options={[{ value: "chain", label: "Chain" }, { value: "seals", label: "Seals" }]} />;
  return part === "chain" ? <Explorer ctx={ctx} parts={parts} /> : <Seals ctx={ctx} parts={parts} />;
}

/** The colour of a table's family; the name always stands beside it. */
function FamilyDot({ id }: { id: number }) {
  const p = usePalette();
  const group = tableGroup(id);
  return <View style={{ width: 10, height: 10, borderRadius: 5, backgroundColor: group ? p[`family-${group}`] : p["text-secondary"] }} />;
}

/** The launch tables in the draw, with the training steps each small AI model has had, in the words of the project. */
export function LaunchTables({ models }: { models: ReadonlyArray<{ table_id: number; code: string; training_only?: boolean; version?: number }> }) {
  const p = usePalette();
  const count = countWord(LAUNCH_TABLES.length);
  const note = trainingOnlyNote(models);
  return (
    <Card title={`${count.charAt(0).toUpperCase()}${count.slice(1)} simulations, ${count} AI models`}>
      <Body muted>Every block is mined by running one of these simulations, drawn at random, each as likely as the others. The block then advances the small AI model of its table by one step.</Body>
      <View>
        {LAUNCH_TABLES.map((id, i) => {
          const label = tableLabel(id) ?? String(id);
          const steps = models.find((m) => m.table_id === id)?.version;
          const taught = typeof steps === "number" ? `${steps.toLocaleString("en-US")} training steps` : null;
          return (
            <View key={id} testID={`launch-table-${id}`} accessible accessibilityLabel={`${label}, ${tableTitle(id)}, one of ${count} equal chances${taught ? `, ${taught}` : ""}`} style={{ flexDirection: "row", alignItems: "center", gap: 14, minHeight: 68, borderBottomWidth: i === LAUNCH_TABLES.length - 1 ? 0 : 1, borderBottomColor: p.hairline }}>
              <FamilyDot id={id} />
              <View style={{ flex: 1, gap: 1 }}>
                <Body strong>{tableTitle(id)}</Body>
                <Text style={{ color: p["text-secondary"], fontFamily: MONO, fontSize: 12 }}>{label}</Text>
              </View>
              {typeof steps === "number" ? (
                <View style={{ alignItems: "flex-end" }}>
                  <Text style={{ color: p.text, fontFamily: DISPLAY, fontWeight: "500", fontSize: 22, letterSpacing: -0.5, fontVariant: ["tabular-nums"] }}>{steps.toLocaleString("en-US")}</Text>
                  <Text style={{ color: p["text-secondary"], fontSize: 12 }}>steps</Text>
                </View>
              ) : null}
            </View>
          );
        })}
      </View>
      <Body muted small>Every 720 blocks a model is scored on records it never trained on, against a constant guess. The score is a measurement only: it changes nothing that is accepted or paid.</Body>
      {note ? <Body muted small testID="training-only">{note}</Body> : null}
    </Card>
  );
}
