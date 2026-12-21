// Network, node and pool settings: what is reachable right now, solo or pool, and the endpoints. Errors say what to do.
import { useState } from "react";

import { Badge, Button, Input, Segmented, Select } from "@swanomaly/ui/components";

import { type Config, type Health, type State, commands, message } from "./commands.ts";
import { useLive } from "./live.tsx";
import { networkName } from "./status.ts";
import { addressPrefix, addressProblem, endpointProblem, networkClosed, usesPreset, withNetwork } from "./network-view.ts";
import { Card, ErrorNote, Facts, Note, Page, Saved } from "./ui.tsx";

type Props = { state: State; onState: (s: State) => void };

function HealthCard({ health, online }: { health: Health | null; online: boolean }) {
  const row = (label: string, h: Health["node"] | Health["api"] | undefined, okText: (h: never) => string) => {
    if (!online) return { label, value: <Badge tone="warning" icon="alert">No internet connection</Badge> };
    if (!h) return { label, value: <Badge>Checking</Badge> };
    return {
      label,
      value: h.ok ? (
        <span className="dk-inline">
          <Badge tone="success" icon="check-circle">Reachable</Badge> <span className="tabular">{okText(h as never)}</span>
        </span>
      ) : (
        <span className="dk-inline">
          <Badge tone="danger" icon="x-circle">Unreachable</Badge>
        </span>
      ),
    };
  };
  const rows = [
    row("Node", health?.node, (h: { network: string; height: number }) => `${networkName(h.network)}, height ${h.height.toLocaleString("en-US")}`),
    row("Public API", health?.api, (h: { height: number }) => `indexed to height ${h.height.toLocaleString("en-US")}`),
  ];
  return (
    <Card title="Connection" description="Checked every few seconds." testId="health">
      <Facts rows={rows} />
      {!online ? (
        <Note icon="alert" tone="warning">
          This computer has no internet connection. Mining resumes by itself when it is back.
        </Note>
      ) : health && !health.node.ok ? (
        <Note icon="alert" tone="warning">
          The node does not answer. Check the endpoint below, and that the node or pool is running. Mining waits and tries again.
        </Note>
      ) : null}
      <p className="dk-muted">This app connects to a node or a pool you choose; it does not run a node of its own.</p>
    </Card>
  );
}

export function NetworkScreen({ state, onState }: Props) {
  const L = useLive();
  const [c, setC] = useState<Config>(state.config);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const mode = c.pool !== null ? "pool" : "solo";
  const nodeProblem = endpointProblem(c.node, mode === "pool" ? "pool endpoint" : "node endpoint");
  const apiProblem = endpointProblem(c.api, "public API endpoint");
  const poolProblem = mode === "pool" ? (c.pool ? addressProblem(c.pool, c.network) : "Enter the pool address.") : null;
  const dirty = JSON.stringify(c) !== JSON.stringify(state.config);
  const closed = networkClosed(c.network, state.mainnet);
  const valid = !nodeProblem && !apiProblem && !poolProblem && closed === null;
  const change = (n: Config) => {
    setC(n);
    setSaved(false);
  };
  const hasPayout = Boolean(state.wallet.address || state.wallet.payout_only);
  return (
    <Page title="Network and pool" subtitle="Where this computer connects, and how it is rewarded.">
      <HealthCard health={L.health} online={L.online} />
      <Card title="Mining mode" description="Solo pays blocks straight to your address. A pool shares rewards and pays your part to your address.">
        <Segmented
          label="Mining mode"
          value={mode}
          options={[
            { value: "solo", label: "Solo", icon: "cube" },
            { value: "pool", label: "Pool", icon: "layers" },
          ]}
          onChange={(m) => change({ ...c, pool: m === "pool" ? (state.config.pool ?? "") : null })}
        />
        {mode === "pool" ? (
          <div className="dk-form dk-measure">
            <Input label="Pool address" mono value={c.pool ?? ""} onChange={(e) => change({ ...c, pool: e.target.value })} error={poolProblem ?? undefined} hint={`The address the pool is paid on. It starts with ${addressPrefix(c.network)}.`} />
            <Note icon="info">In pool mode the endpoint below is the pool's, and your rewards go to the address on the wallet screen.</Note>
          </div>
        ) : null}
        {!hasPayout ? <Note icon="alert" tone="warning">There is no payout address on this computer yet. Create a wallet from the Wallet screen first.</Note> : null}
      </Card>
      <Card title="Endpoints">
        <form
          className="dk-form dk-measure"
          onSubmit={(e) => {
            e.preventDefault();
            if (!valid) return;
            setError(null);
            commands
              .saveConfig(c)
              .then((s) => {
                onState(s);
                setC(s.config);
                setSaved(true);
              })
              .catch((err: unknown) => setError(message(err)));
          }}
        >
          <Select
            label="Network"
            value={c.network}
            onChange={(e) => change(withNetwork(c, e.target.value as Config["network"], state.mainnet))}
            options={[
              { value: "mainnet", label: state.mainnet.open ? "Mainnet" : "Mainnet (not open yet)" },
              { value: "testnet", label: "Testnet" },
              { value: "devnet", label: "Devnet (local)" },
            ]}
            hint={usesPreset(c, state.mainnet) ? "Standard endpoints for this network." : "Custom endpoints."}
          />
          {closed ? <Note icon="alert" tone="warning">{closed}</Note> : null}
          <Input label={mode === "pool" ? "Pool endpoint" : "Node endpoint"} mono value={c.node} onChange={(e) => change({ ...c, node: e.target.value })} error={nodeProblem ?? undefined} />
          <Input label="Public API endpoint" mono value={c.api} onChange={(e) => change({ ...c, api: e.target.value })} error={apiProblem ?? undefined} hint="Used for balance, history and earnings." />
          <div className="dk-row">
            <Button type="submit" variant="primary" disabled={!dirty || !valid}>
              Save
            </Button>
            {c.network !== state.config.network || !usesPreset(c, state.mainnet) ? (
              <Button type="button" variant="ghost" onClick={() => change(withNetwork(c, c.network, state.mainnet))}>
                Use the standard endpoints
              </Button>
            ) : null}
            {saved ? <Saved>Saved. Restart mining to use the new settings.</Saved> : null}
          </div>
          {error ? <ErrorNote error={error} /> : null}
        </form>
      </Card>
    </Page>
  );
}
