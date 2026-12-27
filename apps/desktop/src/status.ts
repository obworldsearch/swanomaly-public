// What the miner is doing, in one answer: running, paused, or needs attention (premium direction, desktop miner).
// Pure, so every state is unit-tested; the screens only draw the result. Every "needs attention" state carries a
// plain sentence that says what to do, never a raw error.
import type { Health, LocalNode, MinerStatus } from "./commands.ts";
import { explainError } from "./advice.ts";
import { MINED_COUNT } from "./launch-tables.ts";

export type StatusKind =
  | "no-payout"
  | "error"
  | "no-network"
  | "node-unreachable"
  | "wrong-network"
  | "paused-heat"
  | "connecting"
  | "waiting"
  | "running"
  | "ready"
  | "stopped";

/** The tone maps to the Badge and Banner tones of the component library. */
export type StatusTone = "live" | "success" | "warning" | "danger" | "neutral" | "info";

export type Screen = "Dashboard" | "AI" | "Science" | "Devices" | "Earnings" | "Seals" | "Wallet" | "Network" | "Settings" | "Diagnostics" | "Updates";

export type StatusAction = { kind: "start"; label: string } | { kind: "stop"; label: string } | { kind: "open"; label: string; screen: Screen };

export interface Status {
  kind: StatusKind;
  tone: StatusTone;
  /** Two or three words for the badge: "Mining", "Paused", "Needs attention". */
  label: string;
  headline: string;
  /** One sentence: what is going on and, when something is wrong, what to do. */
  detail: string;
  action: StatusAction | null;
  /** True for the states the user should look at (warning and danger). */
  attention: boolean;
}

export interface StatusInput {
  /** The computer has a wallet or a payout address, so the miner has someone to pay. */
  hasPayout: boolean;
  miner: MinerStatus;
  /** `null` until the first health check answered. */
  health: Health | null;
  /** `navigator.onLine`. */
  online: boolean;
  pausedForHeat: boolean;
  /** Human name of the table being mined, when known. */
  tableName?: string | null;
  network: string;
  /** The node on this computer, while mining runs on one. */
  localNode?: LocalNode | null;
  /** "On this computer" is the chosen node: the remote node's health says nothing about mining, unless it stands in. */
  localSelected?: boolean;
}

const make = (kind: StatusKind, tone: StatusTone, label: string, headline: string, detail: string, action: StatusAction | null): Status => ({
  kind,
  tone,
  label,
  headline,
  detail,
  action,
  attention: tone === "warning" || tone === "danger",
});

/** The address prefix a node reports for each network the app can be set to. */
const NODE_PREFIX: Record<string, string> = { devnet: "dswnm", testnet: "tswnm", mainnet: "swnm" };
const NETWORK_NAME: Record<string, string> = { dswnm: "devnet", tswnm: "testnet", swnm: "mainnet" };

/** The name of the network a node reports by its address prefix ("swnm" is the mainnet); a name this app does not know is shown as it came. */
export function networkName(raw: string): string {
  return NETWORK_NAME[raw] ?? raw;
}

/** Where the node on this computer stands, in one sentence. */
export function localNodeText(n: LocalNode): string {
  const at = (h: number) => h.toLocaleString("en-US");
  if (n.state === "synced") return `The local node is in step at block ${at(n.height)}, ${n.peers} peer(s).${n.fallback ? " Mining still goes through the remote node." : ""}`;
  const meanwhile = n.fallback ? " Mining goes through the remote node meanwhile." : "";
  if (n.state === "no_peers") return n.fallback ? `The local node has no peer yet.${meanwhile}` : "The local node has no peer yet: mining waits.";
  if (n.state === "syncing") return `The local node is syncing: block ${at(n.height)} of ${at(n.best_height)}.${meanwhile || " Mining waits."}`;
  if (n.state === "stopped") return `The local node stopped: see Diagnostics.${meanwhile}`;
  return `The local node is starting.${meanwhile}`;
}

/** Whether other nodes can connect to the node on this computer, in one sentence; `null` when it said nothing. */
export function reachText(reach: string | undefined, port: number): string | null {
  if (!reach || reach === "off") return null;
  if (reach === "searching") return "Not reachable yet: waiting for the router and for other nodes.";
  if (reach === "no_router") return "Not reachable: no router accepted the request (UPnP is off or not supported). Mining is not affected.";
  if (reach === "shared_address") return "Not reachable: your provider shares one public address between subscribers. Mining is not affected.";
  if (reach === "opened") return `Port ${port} is opened or announced, but no node from outside has connected yet: not proven reachable.`;
  if (reach === "confirmed") return "Reachable: a node from outside has connected to yours.";
  return "Not reachable: the router stopped forwarding the port. Mining is not affected.";
}

/** What is added to a running state while the remote node stands in for the node on this computer. */
function fallbackNote(n: LocalNode | null | undefined): string {
  if (!n?.fallback) return "";
  if (n.state === "stopped") return " The node on this computer is not running (see Diagnostics): mining goes through the remote node.";
  const at = (h: number) => h.toLocaleString("en-US");
  const where = n.state === "syncing" ? ` (block ${at(n.height)} of ${at(n.best_height)})` : "";
  return ` Mining goes through the remote node while the node on this computer catches up${where}.`;
}

/** The network a node answers for when it is not the one the app is set to, or `null` (same network, or a name this app does not know). */
export function otherNetwork(configured: string, nodeNetwork: string): string | null {
  const expected = NODE_PREFIX[configured];
  const seen = NETWORK_NAME[nodeNetwork];
  return expected && seen && nodeNetwork !== expected ? seen : null;
}

export function deriveStatus(i: StatusInput): Status {
  const m = i.miner;
  if (!i.hasPayout) {
    return make("no-payout", "warning", "Needs attention", "There is nowhere to send rewards yet", "Create a wallet, or add a payout address, so blocks and shares have an address to pay.", { kind: "open", label: "Open wallet", screen: "Wallet" });
  }
  const other = i.health && i.health.node.ok ? otherNetwork(i.network, i.health.node.network) : null;
  if (other) {
    return make(
      "wrong-network",
      "warning",
      "Needs attention",
      `This node is on the ${other}, not the ${i.network}`,
      `The app is set to the ${i.network} but the node at this address runs the ${other}. Mining is refused so that no reward goes to the wrong network. Install the latest version of the app, or choose the right network in Network settings.`,
      { kind: "open", label: "Open network settings", screen: "Network" },
    );
  }
  if (m.error) {
    const e = explainError(m.error);
    return make("error", "danger", "Needs attention", e.title, e.todo, { kind: "open", label: "Open diagnostics", screen: "Diagnostics" });
  }
  if (!i.online) {
    const then = m.running ? "Mining picks up again by itself as soon as it is back." : "Press Start once it is back.";
    return make("no-network", "warning", "Offline", "This computer is offline", `Check your internet connection. ${then}`, null);
  }
  if (m.running && i.localNode && !i.localNode.fallback && i.localNode.state !== "synced" && i.localNode.state !== "stopped") {
    return make("connecting", "info", "Syncing", "Waiting for the local node", localNodeText(i.localNode), { kind: "stop", label: "Stop mining" });
  }
  if (i.health && !i.health.node.ok && (!i.localSelected || i.localNode?.fallback)) {
    // Only a miner that is on comes back by itself: a stopped one waits for Start.
    const then = m.running ? "Mining resumes by itself once the node answers." : "Press Start once the node answers.";
    return make("node-unreachable", "warning", "Needs attention", "The node is not answering", `Check your internet connection and the node address in Network settings. ${then}`, { kind: "open", label: "Open network settings", screen: "Network" });
  }
  if (i.pausedForHeat) {
    return make("paused-heat", "warning", "Paused", "Paused: the processor is too hot", "Mining resumes by itself when the processor has cooled by 5 °C. Check the fans and the airflow, or choose a lighter power profile.", { kind: "open", label: "Open devices", screen: "Devices" });
  }
  if (m.running) {
    const via = fallbackNote(i.localNode);
    if (m.network === null) return make("connecting", "info", "Connecting", "Connecting to the node", `Mining starts as soon as the node hands out work. If the node cannot be reached, the app keeps trying by itself.${via}`, { kind: "stop", label: "Stop mining" });
    if (m.table === null) return make("waiting", "info", "Waiting for work", "Waiting for the next table", `The node draws a science table for every block. Mining starts when the draw arrives.${via}`, { kind: "stop", label: "Stop mining" });
    if (m.loading_engine) return make("waiting", "info", "Loading", "Loading the engine for this table", `The engine is downloaded if this computer does not have it yet, then checked before it mines.${via}`, { kind: "stop", label: "Stop mining" });
    if (!m.mining_table) {
      return make("running", "live", "Running", "Waiting for a table it can mine", `This computer has no engine for the table drawn for this block, so it leaves the block to other miners and carries on at the next draw.${i.network === "mainnet" ? ` Each of the ${MINED_COUNT} launch tables is drawn one block in ${MINED_COUNT}.` : ""}${via}`, { kind: "stop", label: "Stop mining" });
    }
    return make("running", "live", "Mining", i.tableName ? `Mining ${i.tableName}` : "Mining", `Searching for blocks and shares on ${i.network}. Each block won here adds one training step to this table's AI, computed by full nodes.${via}`, { kind: "stop", label: "Stop mining" });
  }
  if (m.attempts === 0 && m.blocks === 0) {
    return make("ready", "neutral", "Ready", "Ready to mine", "Press Start. The first figures appear within a few seconds.", { kind: "start", label: "Start mining" });
  }
  return make("stopped", "neutral", "Stopped", "Mining is stopped", "Press Start to search for blocks and shares again.", { kind: "start", label: "Start mining" });
}

/** The one-word state of the miner for the sidebar and the window title. */
export function shortState(s: Status): string {
  return s.kind === "running" ? "Mining" : s.label;
}
