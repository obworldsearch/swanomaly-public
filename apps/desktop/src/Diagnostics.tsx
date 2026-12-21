// Logs and diagnostics: recent log lines with a level filter and search, and one copyable report for support. No secret is in either.
import { useMemo, useState } from "react";

import { Badge, Button, Input, Segmented } from "@swanomaly/ui/components";

import { commands } from "./commands.ts";
import { type LevelFilter, REPORT_LINES, countByLevel, diagnosticsReport, filterLines, levelOf } from "./diagnostics.ts";
import { copyToClipboard, usePoll } from "./hooks.ts";
import { useLive } from "./live.tsx";
import { Card, ErrorNote, Loading, Page, Saved } from "./ui.tsx";
import { VERSION } from "./version.ts";

const logs = () => commands.logs();

export function Diagnostics() {
  const L = useLive();
  const { data, error, reload } = usePoll(logs, 2_000);
  const [level, setLevel] = useState<LevelFilter>("all");
  const [query, setQuery] = useState("");
  const [copied, setCopied] = useState<"report" | "logs" | "failed" | null>(null);
  const lines = data?.lines ?? [];
  const shown = useMemo(() => filterLines(lines, level, query), [lines, level, query]);
  const counts = useMemo(() => countByLevel(lines), [lines]);
  const s = L.state;
  const report = () => {
    const cpu = L.devices?.cpu.name ?? null;
    return diagnosticsReport({
      version: VERSION,
      network: s.config.network,
      node: s.config.node,
      api: s.config.api,
      mode: s.config.pool ? "pool" : "solo",
      walletAddress: s.wallet.address ?? s.wallet.payout_only,
      cores: s.cores,
      power: s.config.power,
      cpuName: cpu,
      gpuNames: (L.devices?.gpus ?? []).map((g) => g.name),
      health: L.health ? { node: L.health.node.ok ? "reachable" : "unreachable", api: L.health.api.ok ? "reachable" : "unreachable" } : null,
      miner: { running: L.miner.running, height: L.miner.height, rate: L.miner.running ? L.miner.attempts_per_second : null, shares: L.miner.shares, sharesAccepted: L.miner.shares_verified, blocks: L.miner.blocks, error: L.miner.error },
      online: L.online,
      engine: `${L.engine.label}: ${L.engine.headline}`,
      logs: lines.slice(-REPORT_LINES),
      generated: new Date().toISOString().replace("T", " ").slice(0, 19) + " UTC",
    });
  };
  const copy = (what: "report" | "logs") =>
    void copyToClipboard(what === "report" ? report() : shown.join("\n")).then((ok) => setCopied(ok ? what : "failed"));
  return (
    <Page title="Diagnostics" subtitle="Recent activity, and a report to send to support. Neither contains your keys, password or recovery phrase.">
      <Card
        title="Support report"
        description="Version, setup, connection and the last lines of the log, in one block of text."
        actions={
          <Button variant="primary" iconStart="copy" onClick={() => copy("report")}>
            Copy the report
          </Button>
        }
      >
        {copied === "report" ? <Saved>Copied. Paste it into your message to support.</Saved> : null}
        {copied === "failed" ? <ErrorNote error="The clipboard is not available. Select the log lines below and copy them by hand." tone="warning" /> : null}
      </Card>
      <Card title="Log" description="Newest at the bottom. Logs never contain simulation outcomes.">
        <div className="dk-logbar">
          <Segmented
            label="Show"
            size="sm"
            value={level}
            options={[
              { value: "all", label: `All ${lines.length}` },
              { value: "warn", label: `Warnings ${counts.warn + counts.error}` },
              { value: "error", label: `Errors ${counts.error}` },
            ]}
            onChange={(v) => setLevel(v as LevelFilter)}
          />
          <div className="dk-logbar__search">
            <Input label="Search the log" value={query} onChange={(e) => setQuery(e.target.value)} />
          </div>
          <Button variant="secondary" size="sm" iconStart="copy" onClick={() => copy("logs")} disabled={shown.length === 0}>
            Copy these lines
          </Button>
          <Button variant="ghost" size="sm" iconStart="refresh" onClick={() => void reload()}>
            Refresh
          </Button>
        </div>
        {copied === "logs" ? <Saved>Copied {shown.length} lines</Saved> : null}
        {error && !data ? <ErrorNote tone="warning" error={error} /> : null}
        {!data && !error ? (
          <Loading label="Reading the log" height={200} />
        ) : (
          <pre className="dk-log" data-testid="logs" tabIndex={0} aria-label="Log lines">
            {shown.length === 0 ? (
              <span className="dk-log__empty">{lines.length === 0 ? "Nothing logged yet." : "No line matches."}</span>
            ) : (
              shown.map((l, i) => (
                <span key={i} className="dk-log__line" data-level={levelOf(l)}>
                  {l}
                  {"\n"}
                </span>
              ))
            )}
          </pre>
        )}
        <p className="dk-muted">
          <Badge tone="neutral">{counts.error} errors</Badge> <Badge tone="neutral">{counts.warn} warnings</Badge>
        </p>
      </Card>
    </Page>
  );
}
