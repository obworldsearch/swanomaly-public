// Network, node and pool settings: what is reachable right now, solo or pool, and the endpoints. Errors say what to do.
import { useState } from "react";

import { Badge, Button, Checkbox, Input, Segmented, Select } from "@swanomaly/ui/components";

import { type Config, type Health, type State, commands, message } from "./commands.ts";
import { useLive } from "./live.tsx";
import { localNodeText, networkName, reachText } from "./status.ts";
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
          This computer has no internet connection. Mining that is on resumes by itself when it is back.
        </Note>
      ) : health && !health.node.ok ? (
        <Note icon="alert" tone="warning">
          The node does not answer. Check the endpoint below, and that the node or pool is running. Mining that is on waits and tries again.
        </Note>
      ) : null}
      <p className="dk-muted">This app connects to the node or pool you choose below, or runs a node of its own if you turn that on.</p>
    </Card>
  );
}

type HelpPatch = Partial<Pick<Config, "help_network" | "help_manual" | "help_port" | "help_max_peers" | "help_upload_mb">>;

/** "Help the network": off until the user has read what it does and agreed. Nothing is asked of the router before that. */
function HelpNetworkCard({ saved, reach, onSave }: { saved: Config; reach: string | undefined; onSave: (patch: HelpPatch) => void }) {
  const [agreed, setAgreed] = useState(false);
  const [manual, setManual] = useState(saved.help_manual);
  const [port, setPort] = useState(String(saved.help_port));
  const [peers, setPeers] = useState(String(saved.help_max_peers));
  const [upload, setUpload] = useState(String(saved.help_upload_mb));
  const whole = (text: string, min: number, max: number) => (/^\d+$/.test(text) && Number(text) >= min && Number(text) <= max ? undefined : `A number from ${min} to ${max}.`);
  const problems = [whole(port, 1024, 65535), whole(peers, 1, 64), whole(upload, 10, 10000)];
  const valid = problems.every((p) => p === undefined);
  const patch = (on: boolean): HelpPatch => ({ help_network: on, help_manual: manual, help_port: Number(port), help_max_peers: Number(peers), help_upload_mb: Number(upload) });
  const on = saved.help_network && saved.local_node;
  const state = reachText(reach, saved.help_port);
  return (
    <Card title="Help the network" description="Optional. Lets other computers connect to the node on this one, so the network does not depend on a few servers. Mining works the same without it, and it earns nothing more.">
      <p>
        What it changes: one port ({port}, TCP and UDP) of the node only is opened to the internet. Your wallet, your keys and the app's own control ports stay on this computer. Other nodes see your public IP address. It uses some bandwidth, and opening a port adds some risk: turn it on only if you accept that.
      </p>
      <p className="dk-muted">
        {manual
          ? `You forward TCP and UDP port ${port} to this computer in your router's settings yourself. Turning this off stops the node from accepting connections; remove the rule in your router yourself.`
          : "The app asks your router to forward that port (UPnP). The rule is removed when you turn this off or close the app, and lapses within an hour if the computer stops abruptly."}
      </p>
      <Checkbox label="I forward the port myself (no automatic request to the router)" checked={manual} onChange={(e) => setManual(e.target.checked)} />
      <div className="dk-form dk-measure">
        <Input label="Port" mono value={port} onChange={(e) => setPort(e.target.value)} error={problems[0]} />
        <Input label="Nodes accepted at once" mono value={peers} onChange={(e) => setPeers(e.target.value)} error={problems[1]} />
        <Input label="Upload ceiling for chain downloads (MB per hour)" mono value={upload} onChange={(e) => setUpload(e.target.value)} error={problems[2]} />
      </div>
      {on ? (
        <>
          {state ? <p className="dk-muted">{state}</p> : <p className="dk-muted">The state shows here while mining runs on the node of this computer.</p>}
          <div className="dk-row">
            <Button type="button" variant="primary" disabled={!valid} onClick={() => onSave(patch(true))}>
              Apply
            </Button>
            <Button type="button" variant="ghost" onClick={() => onSave({ help_network: false })}>
              Turn off
            </Button>
          </div>
        </>
      ) : (
        <>
          <Checkbox
            label={manual ? "I understand, and I want other computers to be able to connect to my node" : "I understand, and I allow the app to change my router's port settings"}
            checked={agreed}
            onChange={(e) => setAgreed(e.target.checked)}
          />
          <div className="dk-row">
            <Button
              type="button"
              variant="primary"
              disabled={!agreed || !valid || !saved.local_node}
              onClick={() => onSave(patch(true))}
            >
              Turn on
            </Button>
          </div>
          {!saved.local_node ? <p className="dk-muted">Save "On this computer" first.</p> : null}
        </>
      )}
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
    <Page title="Network and pool" subtitle="Where this computer connects, and how it is rewarded." scene={{ kind: "haze" }}>
      <HealthCard health={L.health} online={L.online} />
      <Card title="Mining mode" description="Solo pays blocks straight to your address. A pool shares rewards and pays your part to your address.">
        <Segmented
          label="Mining mode"
          value={mode}
          options={[
            { value: "solo", label: "Solo", icon: "cube" },
            { value: "pool", label: "Pool", icon: "layers" },
          ]}
          onChange={(m) => change({ ...c, pool: m === "pool" ? (state.config.pool ?? "") : null, local_node: m === "solo" && c.local_node })}
        />
        {mode === "pool" ? (
          <div className="dk-form dk-measure">
            <Input label="Pool address" mono value={c.pool ?? ""} onChange={(e) => change({ ...c, pool: e.target.value })} error={poolProblem ?? undefined} hint={`The address the pool is paid on. It starts with ${addressPrefix(c.network)}.`} />
            <Note icon="info">In pool mode the endpoint below is the pool's, and your rewards go to the address on the wallet screen.</Note>
          </div>
        ) : null}
        {!hasPayout ? <Note icon="alert" tone="warning">There is no payout address on this computer yet. Create a wallet from the Wallet screen first.</Note> : null}
      </Card>
      {mode === "solo" ? (
        <Card title="Node" description="A node on this computer downloads the chain and checks every block itself. While it catches up, or if it stops, mining goes through the remote node. It uses more disk, memory and bandwidth. It is on by default with at least 4 processor threads, 8 GB of memory and 10 GB of free disk space. It does not make the model learn more: every node computes the same single training step per block.">
          <Segmented
            label="Node"
            value={c.local_node ? "local" : "remote"}
            options={[
              { value: "remote", label: "Remote node", icon: "layers" },
              { value: "local", label: "On this computer", icon: "cube" },
            ]}
            onChange={(v) => change({ ...c, local_node: v === "local" })}
          />
          {L.localNode ? <p className="dk-muted tabular">{localNodeText(L.localNode)}</p> : null}
          <p className="dk-muted">Balance and history still come from the public API endpoint. Save, then restart mining.</p>
        </Card>
      ) : null}
      {mode === "solo" && c.local_node ? (
        <HelpNetworkCard
          saved={state.config}
          reach={L.localNode?.reach}
          onSave={(patch) => {
            setError(null);
            commands
              .saveConfig({ ...state.config, ...patch })
              .then((s) => {
                onState(s);
                setC((draft) => ({ ...draft, ...patch }));
              })
              .catch((err: unknown) => setError(message(err)));
          }}
        />
      ) : null}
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
              // The testnet is closed: it is listed only for a configuration that still names it, so it can be left.
              ...(state.config.network === "testnet" ? [{ value: "testnet", label: "Testnet (closed)" }] : []),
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
