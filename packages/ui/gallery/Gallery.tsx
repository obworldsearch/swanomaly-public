// Static gallery of the component library: every component in every state, rendered on the server.
// Built by gallery/build.mjs into gallery/dist/index.html. Sample data is invented, never real.
import type { ReactNode } from "react";
import {
  Amount,
  Badge,
  Banner,
  Breadcrumb,
  Button,
  Checkbox,
  Chip,
  Dialog,
  EmptyState,
  ErrorState,
  Hash,
  ICON_NAMES,
  Icon,
  IconButton,
  Input,
  LiveIndicator,
  PROOF_STATES,
  Pagination,
  ProofStatus,
  Segmented,
  Select,
  Skeleton,
  SkeletonGroup,
  StatTile,
  Switch,
  Table,
  Tabs,
  Toast,
  ToastRegion,
  Tooltip,
  type Column,
  type ProofState,
} from "@swanomaly/ui/components";

/* ---------- Layout helpers of the gallery itself ---------- */

function Section({ id, title, lead, children }: { id: string; title: string; lead?: string; children: ReactNode }) {
  return (
    <section id={id} className="g-section" aria-labelledby={`${id}-h`}>
      <header className="g-section__head">
        <h2 id={`${id}-h`} className="g-h2">{title}</h2>
        {lead ? <p className="g-lead">{lead}</p> : null}
      </header>
      <div className="g-section__body">{children}</div>
    </section>
  );
}

function Specimen({ label, children, wide = false, stack = false }: { label: string; children: ReactNode; wide?: boolean; stack?: boolean }) {
  return (
    <div className="g-specimen" data-wide={wide || undefined}>
      <p className="g-caption">{label}</p>
      <div className={stack ? "g-stack" : "g-row"}>{children}</div>
    </div>
  );
}

/* ---------- Invented sample data ---------- */

function pseudoHash(seed: number, length = 64): string {
  let x = (seed * 2654435761) >>> 0 || 1;
  let out = "";
  while (out.length < length) {
    x ^= x << 13;
    x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5;
    x >>>= 0;
    out += x.toString(16).padStart(8, "0");
  }
  return out.slice(0, length);
}
const hash = (n: number) => `0x${pseudoHash(n, 62)}`;

interface Block {
  height: number;
  hash: string;
  status: ProofState;
  txs: number;
  reward: bigint;
  age: string;
  ageSeconds: number;
}

const BLOCKS: Block[] = [
  { height: 184_302, hash: hash(1), status: "verified", txs: 48, reward: 500_000_000n, age: "12 s ago", ageSeconds: 12 },
  { height: 184_301, hash: hash(2), status: "replayed", txs: 31, reward: 500_000_000n, age: "1 min ago", ageSeconds: 71 },
  { height: 184_300, hash: hash(3), status: "pending", txs: 7, reward: 500_000_000n, age: "2 min ago", ageSeconds: 131 },
  { height: 184_299, hash: hash(4), status: "verified", txs: 112, reward: 512_345_678n, age: "3 min ago", ageSeconds: 205 },
  { height: 184_298, hash: hash(5), status: "rejected", txs: 0, reward: 0n, age: "5 min ago", ageSeconds: 300 },
  { height: 184_297, hash: hash(6), status: "stale", txs: 26, reward: 500_000_000n, age: "6 min ago", ageSeconds: 366 },
];

const blockColumns: Column<Block>[] = [
  { id: "height", header: "Height", numeric: true, sortValue: (b) => b.height, cell: (b) => b.height.toLocaleString("en-US"), width: "7rem" },
  { id: "hash", header: "Block hash", cell: (b) => <Hash value={b.hash} kind="block" href="#" /> },
  { id: "proof", header: "Proof", sortValue: (b) => b.status, cell: (b) => <ProofStatus status={b.status} size="sm" />, width: "9rem" },
  { id: "txs", header: "Transactions", numeric: true, sortValue: (b) => b.txs, cell: (b) => b.txs, width: "9rem" },
  { id: "reward", header: "Reward", numeric: true, sortValue: (b) => b.reward, cell: (b) => <Amount value={b.reward} />, width: "14rem" },
  { id: "age", header: "Age", numeric: true, sortValue: (b) => b.ageSeconds, cell: (b) => b.age, width: "7rem" },
];

const HASHRATE = [31, 33, 32, 36, 35, 39, 41, 40, 44, 43, 47, 46, 51, 49, 53];
const FEES = [12, 11, 14, 13, 9, 10, 8, 9, 7, 8, 6, 7];

/* ---------- Sections ---------- */

function Overview() {
  return (
    <Section id="overview" title="Overview" lead="The components together, on the three surfaces: page, card and overlay. A calm base: hairlines, quiet chrome, data in front.">
      <div className="g-tiles g-tiles--three">
        <StatTile label="Chain height" value="184,302" aside={<LiveIndicator />} delta={{ value: "+144", direction: "up", tone: "neutral", label: "last 24 h" }} trend={HASHRATE} trendLabel="Blocks per hour, last 15 hours" />
        <StatTile label="Network hashrate" value="48.78" unit="MH/s" delta={{ value: "+4.2%", direction: "up", tone: "positive", label: "vs previous 24 h" }} trend={HASHRATE} trendLabel="Hashrate, last 24 hours" />
        <StatTile label="Active miners" value="1,284" delta={{ value: "−12", direction: "down", tone: "negative", label: "vs yesterday" }} trend={[40, 42, 41, 44, 43, 41, 39, 40, 38, 37]} trendLabel="Active miners, last 10 days" />
      </div>
      <div className="g-card g-card--flush">
        <Breadcrumb label="Breadcrumb, latest blocks" items={[{ label: "Explorer", href: "#" }, { label: "Blocks", href: "#" }, { label: "Latest" }]} className="g-crumbs" />
        <Table caption="Latest blocks" columns={blockColumns} rows={BLOCKS} getRowId={(b) => String(b.height)} selectedId="184301" onRowSelect={() => undefined} defaultSort={null} className="g-table-flush" />
        <div className="g-card__foot">
          <Pagination label="Latest blocks pages" page={1} pageCount={9200} hrefFor={(p) => `#page-${p}`} summary={{ pageSize: 6, total: 55_200, noun: "blocks" }} />
        </div>
      </div>
    </Section>
  );
}

function Foundations() {
  const roles = [
    ["Data XL", "g-type g-type--xl", "184,302"],
    ["Title", "g-type g-type--title", "Block 184,302"],
    ["Body", "g-type g-type--body", "A block is verified when independent nodes replay its proof and reach the same result."],
    ["Label", "g-type g-type--label", "Transactions"],
    ["Caption", "g-type g-type--caption", "Updated 12 s ago"],
    ["Mono", "g-type g-type--mono", "0x3f9a7c1e…2b8d04"],
  ] as const;
  return (
    <Section id="foundations" title="Foundations" lead="Surfaces, type roles and the icon set (outline, 1.5 px stroke at 16, 20 and 24 px).">
      <Specimen label="Surfaces: background, surface, raised, overlay, hover, selected" wide>
        {["bg", "surface", "raised", "overlay", "surface-hover", "selected"].map((s) => (
          <div key={s} className="g-swatch" style={{ background: `var(--theme-${s})` }}>
            <span>{s}</span>
          </div>
        ))}
      </Specimen>
      <Specimen label="Type roles" wide stack>
        {roles.map(([name, cls, text]) => (
          <div key={name} className="g-role">
            <span className="g-role__name">{name}</span>
            <span className={cls}>{text}</span>
          </div>
        ))}
      </Specimen>
      <Specimen label="Icon sizes (stroke stays 1.5 px)">
        {([16, 20, 24] as const).map((s) => (
          <span key={s} className="g-iconsize"><Icon name="shield-check" size={s} /><span>{s} px</span></span>
        ))}
      </Specimen>
      <Specimen label={`Icon set, ${ICON_NAMES.length} icons`} wide>
        <ul className="g-icons">
          {ICON_NAMES.map((n) => (
            <li key={n}><Icon name={n} size={24} /><span>{n}</span></li>
          ))}
        </ul>
      </Specimen>
    </Section>
  );
}

function Buttons() {
  const variants = ["primary", "secondary", "ghost", "critical"] as const;
  return (
    <Section id="button" title="Button and IconButton" lead="Primary is neutral and high-contrast so signal orange stays the one anomaly of a view; critical is reserved for irreversible actions.">
      {variants.map((v) => (
        <Specimen key={v} label={`${v}: default, hover, active, focus, disabled, loading`}>
          <Button variant={v}>Send transfer</Button>
          <Button variant={v} data-force="hover">Send transfer</Button>
          <Button variant={v} data-force="active">Send transfer</Button>
          <Button variant={v} data-force="focus">Send transfer</Button>
          <Button variant={v} disabled>Send transfer</Button>
          <Button variant={v} loading>Sending</Button>
        </Specimen>
      ))}
      <Specimen label="Sizes: small 28, medium 36, large 44 px">
        <Button variant="primary" size="sm">Small</Button>
        <Button variant="primary" size="md">Medium</Button>
        <Button variant="primary" size="lg">Large</Button>
        <Button size="sm">Small</Button>
        <Button size="md">Medium</Button>
        <Button size="lg">Large</Button>
      </Specimen>
      <Specimen label="Icon slots">
        <Button variant="primary" iconStart="send">Send</Button>
        <Button iconStart="download">Receive</Button>
        <Button iconEnd="arrow-right">Continue</Button>
        <Button variant="ghost" iconEnd="external-link">Open in explorer</Button>
        <Button variant="critical" iconStart="lock">Lock wallet</Button>
      </Specimen>
      <Specimen label="Full width" stack>
        <Button variant="primary" size="lg" fullWidth iconEnd="arrow-right">Review transfer</Button>
      </Specimen>
      <Specimen label="IconButton: ghost, secondary, primary, critical; sizes; pressed; disabled; loading">
        <IconButton label="Copy address" icon="copy" />
        <IconButton label="Copy address" icon="copy" data-force="hover" />
        <IconButton label="Copy address" icon="copy" data-force="focus" />
        <IconButton label="Refresh" icon="refresh" variant="secondary" />
        <IconButton label="Add recipient" icon="plus" variant="primary" />
        <IconButton label="Delete wallet" icon="trash" variant="critical" />
        <IconButton label="Small" icon="settings" size="sm" />
        <IconButton label="Large" icon="settings" size="lg" variant="secondary" />
        <IconButton label="Show hidden values" icon="eye" pressed />
        <IconButton label="Filter" icon="filter" disabled />
        <IconButton label="Refreshing" icon="refresh" variant="secondary" loading />
      </Specimen>
    </Section>
  );
}

function Fields() {
  return (
    <Section id="input" title="Input and Select" lead="Visible label always; hint below; errors say what happened and what to do. Borders reach 3:1 against every surface.">
      <div className="g-grid2">
        <Specimen label="Default, with hint" stack>
          <Input label="Recipient address" placeholder="Paste or type an address" hint="Addresses start with swn1 and are 43 characters long." mono />
        </Specimen>
        <Specimen label="Filled, with start icon" stack>
          <Input label="Search" startIcon="search" defaultValue="184302" />
        </Specimen>
        <Specimen label="Hover" stack>
          <Input label="Amount" suffix="SWNM" defaultValue="12.50000000" data-force="hover" inputMode="decimal" />
        </Specimen>
        <Specimen label="Focus" stack>
          <Input label="Amount" suffix="SWNM" defaultValue="12.50000000" data-force="focus" inputMode="decimal" />
        </Specimen>
        <Specimen label="Error" stack>
          <Input label="Amount" suffix="SWNM" defaultValue="9,999" error="This is more than your available balance of 1,204.50 SWNM. Enter a smaller amount." inputMode="decimal" />
        </Specimen>
        <Specimen label="Disabled" stack>
          <Input label="Network fee" defaultValue="0.00000700 SWNM" disabled hint="Set by the network." />
        </Specimen>
        <Specimen label="Optional, large" stack>
          <Input label="Note" optional size="lg" placeholder="What is this for?" />
        </Specimen>
        <Specimen label="Select: default, placeholder" stack>
          <Select label="Network" options={[{ value: "main", label: "Mainnet" }, { value: "test", label: "Testnet" }, { value: "dev", label: "Devnet", disabled: true }]} defaultValue="main" />
          <Select label="Fee priority" placeholder="Choose a priority" options={[{ value: "low", label: "Low" }, { value: "normal", label: "Normal" }, { value: "high", label: "High" }]} hint="Higher priority confirms sooner." />
        </Specimen>
        <Specimen label="Select: focus, error, disabled" stack>
          <Select label="Network" data-force="focus" options={[{ value: "main", label: "Mainnet" }]} defaultValue="main" />
          <Select label="Account" error="Choose an account to continue." placeholder="Choose an account" options={[{ value: "a", label: "Main account" }]} />
          <Select label="Region" disabled options={[{ value: "a", label: "Automatic" }]} defaultValue="a" />
        </Specimen>
      </div>
    </Section>
  );
}

function Toggles() {
  return (
    <Section id="toggles" title="Switch, Checkbox and Segmented control" lead="Native inputs underneath: Space toggles, arrow keys move inside a segmented group.">
      <div className="g-grid2">
        <Specimen label="Switch: off, on, hover, focus, disabled" stack>
          <Switch label="Show testnet networks" />
          <Switch label="Share anonymous crash reports" defaultChecked description="Never includes keys, addresses or balances." />
          <Switch label="Hover" data-force="hover" />
          <Switch label="Focus" data-force="focus" defaultChecked />
          <Switch label="Disabled off" disabled />
          <Switch label="Disabled on" disabled defaultChecked />
        </Specimen>
        <Specimen label="Checkbox: off, on, indeterminate, hover, focus, disabled" stack>
          <Checkbox label="I have written down my recovery phrase" />
          <Checkbox label="Remember this device" defaultChecked description="You will not be asked to confirm again for 30 days." />
          <Checkbox label="Select all blocks" indeterminate />
          <Checkbox label="Hover" data-force="hover" />
          <Checkbox label="Focus" data-force="focus" defaultChecked />
          <Checkbox label="Disabled" disabled />
          <Checkbox label="Disabled checked" disabled defaultChecked />
        </Specimen>
        <Specimen label="Segmented: medium, small, with icons, disabled option" stack>
          <Segmented label="Time range" options={[{ value: "1h", label: "1 h" }, { value: "24h", label: "24 h" }, { value: "7d", label: "7 d" }, { value: "30d", label: "30 d" }]} defaultValue="24h" />
          <Segmented label="Density" size="sm" options={[{ value: "comfortable", label: "Comfortable" }, { value: "compact", label: "Compact" }]} defaultValue="compact" />
          <Segmented label="View" options={[{ value: "table", label: "Table", icon: "layers" }, { value: "activity", label: "Activity", icon: "activity" }, { value: "blocks", label: "Blocks", icon: "cube", disabled: true }]} defaultValue="table" />
          <Segmented label="Focus" data-force="focus" options={[{ value: "a", label: "Sent" }, { value: "b", label: "Received" }]} defaultValue="a" />
        </Specimen>
      </div>
    </Section>
  );
}

function TabsSection() {
  return (
    <Section id="tabs" title="Tabs" lead="Automatic activation. Left and Right move and select, Home and End jump to the ends; the panel is a tab stop.">
      <Specimen label="Tabs with counts and a disabled tab" wide stack>
        <Tabs
          label="Block details"
          items={[
            { id: "overview", label: "Overview", panel: <p className="g-p">Height, time, miner, size and the proof status of this block.</p> },
            { id: "txs", label: "Transactions", count: "48", panel: <p className="g-p">The 48 transactions included in this block, newest first.</p> },
            { id: "proof", label: "Proof", icon: "shield-check", panel: <p className="g-p">The attempt, the nonce and the replay by independent nodes.</p> },
            { id: "raw", label: "Raw data", disabled: true, panel: null },
          ]}
        />
      </Specimen>
    </Section>
  );
}

function Overlays() {
  return (
    <Section id="overlays" title="Tooltip, Dialog, Toast and Banner" lead="Overlays are the only components that cast a shadow. Dialogs use the native element: the platform traps focus and restores it.">
      <Specimen label="Tooltip: shown on hover and keyboard focus, dismissed with Escape (open below for the picture)">
        <span className="g-tipframe">
          <Tooltip content="Copy the full address" placement="top"><IconButton label="Copy address" icon="copy" variant="secondary" /></Tooltip>
        </span>
        <span className="g-tipframe"><Tooltip content="Hashes are shown with the first 8 and last 6 characters" placement="bottom"><Button variant="ghost" iconStart="help">How are hashes shown?</Button></Tooltip></span>
        <span className="g-tipframe" data-open-tip=""><Tooltip content="Verified by this client" placement="top"><Badge icon="shield-check">Verified</Badge></Tooltip></span>
      </Specimen>
      <Specimen label="Dialog: confirmation (open it for the modal)" wide>
        <Button variant="secondary" data-swn-open="dlg-live">Open dialog</Button>
        <Button variant="critical" data-swn-open="dlg-critical">Delete wallet</Button>
        <Dialog id="dlg-live" open={false} onClose={() => undefined} title="Review transfer" description="Check the details. Transfers cannot be reversed once the network confirms them." footer={<><Button variant="ghost" data-swn-close="">Cancel</Button><Button variant="primary" data-swn-close="">Send 12.5 SWNM</Button></>}>
          <dl className="g-dl"><dt>To</dt><dd><Hash value="swn1q8f3k2m9x7v4c6n0p5t1w8y2z4a6b9d3e5g7h" kind="address" /></dd><dt>Amount</dt><dd><Amount value={1_250_000_000n} /></dd><dt>Network fee</dt><dd><Amount value={700n} /></dd></dl>
        </Dialog>
        <Dialog id="dlg-critical" size="sm" open={false} onClose={() => undefined} title="Delete this wallet?" description="This removes the wallet from this device. Without your recovery phrase you cannot get it back." footer={<><Button variant="secondary" data-swn-close="">Keep wallet</Button><Button variant="critical" data-swn-close="">Delete wallet</Button></>} />
      </Specimen>
      <div className="g-grid2">
        <Specimen label="Dialog, static preview: confirmation" stack>
          <Dialog preview id="dlg-prev1" open onClose={() => undefined} title="Review transfer" description="Check the details. Transfers cannot be reversed once the network confirms them." footer={<><Button variant="ghost">Cancel</Button><Button variant="primary">Send 12.5 SWNM</Button></>}>
            <dl className="g-dl"><dt>To</dt><dd><Hash value="swn1q8f3k2m9x7v4c6n0p5t1w8y2z4a6b9d3e5g7h" kind="address" /></dd><dt>Amount</dt><dd><Amount value={1_250_000_000n} /></dd><dt>Network fee</dt><dd><Amount value={700n} /></dd></dl>
          </Dialog>
        </Specimen>
        <Specimen label="Dialog, static preview: critical, small" stack>
          <Dialog preview id="dlg-prev2" size="sm" open onClose={() => undefined} title="Delete this wallet?" description="This removes the wallet from this device. Without your recovery phrase you cannot get it back." footer={<><Button variant="secondary">Keep wallet</Button><Button variant="critical">Delete wallet</Button></>} />
        </Specimen>
      </div>
      <Specimen label="Toast: neutral, success, info, warning, danger" stack>
        <ToastRegion inline>
          <Toast title="Address copied" />
          <Toast tone="success" title="Transfer sent" description="It will confirm in about 2 minutes." onDismiss={() => undefined} action={<Button size="sm" variant="secondary">View transfer</Button>} />
          <Toast tone="info" title="Syncing" description="Block 184,102 of 184,302." onDismiss={() => undefined} />
          <Toast tone="warning" title="Fee changed" description="The network fee rose to 0.00001200 SWNM." onDismiss={() => undefined} />
          <Toast tone="danger" title="Transfer failed" description="The network did not accept it. Your balance has not changed." onDismiss={() => undefined} />
        </ToastRegion>
      </Specimen>
      <Specimen label="Banner: info, success, warning, danger, neutral with action" stack wide>
        <Banner tone="info" title="Replay in progress">Independent nodes are replaying block 184,302. This takes about a minute.</Banner>
        <Banner tone="success" title="Proof verified" onDismiss={() => undefined}>This client replayed the proof and reached the same result.</Banner>
        <Banner tone="warning" title="You are viewing an older block" action={<Button size="sm" variant="secondary">Go to latest</Button>}>The chain is 12 blocks ahead.</Banner>
        <Banner tone="danger" title="Connection lost" action={<Button size="sm" variant="secondary" iconStart="refresh">Retry</Button>}>Figures may be out of date. Check your network and try again.</Banner>
        <Banner tone="neutral" title="Read-only mode">Unlock your wallet to send transfers.</Banner>
      </Specimen>
    </Section>
  );
}

function Badges() {
  return (
    <Section id="badge" title="Badge and Chip" lead="Badges label; chips filter. Status is never colour alone.">
      <Specimen label="Badge tones, with dot">
        <Badge dot>Neutral</Badge>
        <Badge tone="info" dot>Info</Badge>
        <Badge tone="success" dot>Active</Badge>
        <Badge tone="warning" dot>Degraded</Badge>
        <Badge tone="danger" dot>Offline</Badge>
        <Badge tone="live" dot>Live</Badge>
        <Badge mono>v0.9.4</Badge>
        <Badge icon="lock">Read-only</Badge>
      </Specimen>
      <Specimen label="Chip: default, hover, focus, selected, with icon, removable, disabled">
        <Chip>All blocks</Chip>
        <Chip data-force="hover">Hover</Chip>
        <Chip data-force="focus">Focus</Chip>
        <Chip selected>Verified</Chip>
        <Chip icon="filter">Filters</Chip>
        <Chip selected onRemove={() => undefined}>Last 24 h</Chip>
        <Chip disabled>Unavailable</Chip>
      </Specimen>
    </Section>
  );
}

function Tables() {
  return (
    <Section id="table" title="Table" lead="Sticky header, right-aligned tabular numbers, hover and selected row tokens, keyboard focus on rows. Unknown values sort last, never as zero.">
      <Specimen label="Comfortable, sortable, selectable (click a header, click or arrow to a row)" wide stack>
        <Table caption="Latest blocks, comfortable" columns={blockColumns} rows={BLOCKS} getRowId={(b) => String(b.height)} selectedId="184301" onRowSelect={() => undefined} defaultSort={{ columnId: "height", direction: "desc" }} />
      </Specimen>
      <Specimen label="Compact, with a hovered row" wide stack>
        <Table caption="Latest blocks, compact" density="compact" forceHoverId="184300" columns={blockColumns} rows={BLOCKS} getRowId={(b) => String(b.height)} onRowSelect={() => undefined} />
      </Specimen>
      <Specimen label="Sticky header in a scroll area (focusable)" wide stack>
        <Table caption="Blocks, scrolling" maxHeight="14rem" density="compact" columns={blockColumns} rows={[...BLOCKS, ...BLOCKS.map((b, i) => ({ ...b, height: b.height - 6, hash: hash(20 + i) })), ...BLOCKS.map((b, i) => ({ ...b, height: b.height - 12, hash: hash(40 + i) }))]} getRowId={(b) => String(b.height)} />
      </Specimen>
      <div className="g-grid2">
        <Specimen label="Loading" stack>
          <Table caption="Blocks, loading" columns={blockColumns.slice(0, 4)} rows={[]} getRowId={() => ""} loading loadingRows={3} />
        </Specimen>
        <Specimen label="Empty" stack>
          <Table caption="Blocks, empty" columns={blockColumns.slice(0, 4)} rows={[]} getRowId={() => ""} empty={<EmptyState title="No blocks yet" icon="cube">Blocks appear here as soon as the network produces them.</EmptyState>} />
        </Specimen>
      </div>
    </Section>
  );
}

function Stats() {
  return (
    <Section id="stat" title="StatTile" lead="One headline figure in the fluid data-xl role, a label, a delta (arrow and sign, never colour alone) and an optional trend line. Unknown is shown as unknown.">
      <div className="g-tiles">
        <StatTile label="Network hashrate" value="48.78" unit="MH/s" delta={{ value: "+4.2%", direction: "up", tone: "positive", label: "vs previous 24 h" }} trend={HASHRATE} trendLabel="Hashrate, last 24 hours" />
        <StatTile label="Active miners" value="1,284" aside={<LiveIndicator />} delta={{ value: "−12", direction: "down", tone: "negative", label: "vs yesterday" }} trend={[40, 42, 41, 44, 43, 41, 39, 40, 38, 37]} trendLabel="Active miners, last 10 days" />
        <StatTile label="Total supply" value="20,000,000" unit="SWNM" delta={{ value: "0.0%", direction: "flat", tone: "neutral", label: "no change" }} />
        <StatTile label="Last block" value={null} aside={<Badge tone="warning" dot>No data</Badge>} />
        <StatTile label="Pending transactions" value="" loading />
      </div>
      <Specimen label="Dense size (data role)" wide stack>
        <div className="g-tiles g-tiles--dense">
          <StatTile size="lg" label="Height" value="184,302" />
          <StatTile size="lg" label="Blocks per hour" value="6.0" delta={{ value: "+0.2", direction: "up", tone: "neutral" }} />
          <StatTile size="lg" label="Median fee" value="0.000007" unit="SWNM" trend={FEES} trendLabel="Median fee" />
          <StatTile size="lg" label="Peers" value="42" />
        </div>
      </Specimen>
    </Section>
  );
}

function Chain() {
  const full = hash(7);
  return (
    <Section id="chain" title="Hash, Address, Amount, ProofStatus and LiveIndicator" lead="Monospace hashes with a middle ellipsis (first 8, last 6); the full value is in the title and read by screen readers. Amounts keep eight decimals; unknown is not zero.">
      <div className="g-grid2">
        <Specimen label="Hash: default, link, short value, no copy" stack>
          <Hash value={full} />
          <Hash value={hash(8)} kind="block" href="#" />
          <Hash value="swn1q8f3k2m9x7v4c6n0p5t1w8y2z4a6b9d3e5g7h" kind="address" />
          <Hash value="0x1a2b3c4d5e" />
          <Hash value={hash(9)} copyable={false} />
        </Specimen>
        <Specimen label="Copy button: default, hover, focus, copied, failed" stack>
          <Hash value={hash(10)} />
          <Hash value={hash(11)} kind="transaction" data-force="hover" />
          <Hash value={hash(15)} kind="transaction" data-force="focus" />
          <span className="g-pad"><Hash value={hash(12)} previewState="copied" /></span>
          <span className="g-pad"><Hash value={hash(13)} previewState="failed" kind="address" /></span>
        </Specimen>
        <Specimen label="Full value, wrapped (detail pages)" stack>
          <Hash value={hash(14)} full />
        </Specimen>
        <Specimen label="Amount: fixed 8 decimals, tabular; fraction and unit lighter" stack>
          <div className="g-amounts">
            <Amount value={120_450_000_000n} />
            <Amount value={7n} />
            <Amount value={123_456_789_012n} />
            <Amount value={2_000_000_000_000_000n} />
          </div>
        </Specimen>
        <Specimen label="Amount: deltas, fewer decimals, unknown, large" stack>
          <div className="g-amounts">
            <Amount value={1_250_000_000n} delta />
            <Amount value={-250_000_000n} delta />
            <Amount value={0n} delta />
            <Amount value={150_999_999n} decimals={2} />
            <Amount value={null} />
            <Amount value={120_450_000_000n} size="lg" decimals={4} />
          </div>
        </Specimen>
        <Specimen label="ProofStatus: icon, colour and text, medium and small" stack>
          <div className="g-row">{PROOF_STATES.map((s) => <ProofStatus key={s} status={s} />)}</div>
          <div className="g-row">{PROOF_STATES.map((s) => <ProofStatus key={s} status={s} size="sm" />)}</div>
          <div className="g-row"><ProofStatus status="replayed" label="Replayed by 12 nodes" /></div>
        </Specimen>
        <Specimen label="LiveIndicator: live, connecting, offline (the pulse stops with reduced motion)" stack>
          <div className="g-row"><LiveIndicator /><LiveIndicator state="connecting" /><LiveIndicator state="offline" /><LiveIndicator label="Live, block 184,302" /></div>
        </Specimen>
      </div>
    </Section>
  );
}

function Navigation() {
  return (
    <Section id="nav" title="Breadcrumb and Pagination">
      <Specimen label="Breadcrumb: three levels, with a hash" wide stack>
        <Breadcrumb label="Breadcrumb, block" items={[{ label: "Explorer", href: "#" }, { label: "Blocks", href: "#" }, { label: "184,302" }]} />
        <Breadcrumb label="Breadcrumb, address" items={[{ label: "Explorer", href: "#" }, { label: "Addresses", href: "#" }, { label: "swn1q8f3k2…g7h", mono: true }]} />
      </Specimen>
      <Specimen label="Pagination: first page, middle, last, few pages, buttons" wide stack>
        <Pagination label="Transactions, first page" page={1} pageCount={40} hrefFor={(p) => `#p${p}`} summary={{ pageSize: 20, total: 800, noun: "transactions" }} />
        <Pagination label="Transactions, middle page" page={20} pageCount={40} hrefFor={(p) => `#p${p}`} summary={{ pageSize: 20, total: 800, noun: "transactions" }} />
        <Pagination label="Transactions, last page" page={40} pageCount={40} hrefFor={(p) => `#p${p}`} />
        <Pagination label="Transactions, few pages" page={2} pageCount={4} onPageChange={() => undefined} />
      </Specimen>
    </Section>
  );
}

function States() {
  return (
    <Section id="states" title="EmptyState, ErrorState and Skeleton" lead="Honest states: nothing yet, failed, loading. Plain words and one clear next step; no raw exception text.">
      <div className="g-grid2">
        <Specimen label="EmptyState" stack>
          <EmptyState title="No transactions yet" actions={<><Button variant="primary" iconStart="download">Receive SWNM</Button><Button variant="ghost">How it works</Button></>}>
            When you send or receive SWNM, the transfers will appear here.
          </EmptyState>
        </Specimen>
        <Specimen label="ErrorState" stack>
          <ErrorState title="We could not load the blocks" reference="req-7f3a91" actions={<Button variant="secondary" iconStart="refresh">Try again</Button>}>
            The network did not answer in time. Your data is safe. Check your connection and try again.
          </ErrorState>
        </Specimen>
        <Specimen label="Skeleton: text lines, block, circle (breathing; still with reduced motion)" stack>
          <SkeletonGroup>
            <Skeleton width="40%" />
            <Skeleton />
            <Skeleton width="85%" />
            <div className="g-row"><Skeleton shape="circle" width="2.5rem" /><Skeleton shape="block" width="100%" height="2.5rem" /></div>
          </SkeletonGroup>
        </Specimen>
      </div>
    </Section>
  );
}

const NAV: Array<[string, string]> = [
  ["overview", "Overview"],
  ["foundations", "Foundations"],
  ["button", "Button"],
  ["input", "Input and Select"],
  ["toggles", "Switch, Checkbox, Segmented"],
  ["tabs", "Tabs"],
  ["overlays", "Tooltip, Dialog, Toast, Banner"],
  ["badge", "Badge and Chip"],
  ["table", "Table"],
  ["stat", "StatTile"],
  ["chain", "Hash, Amount, Proof, Live"],
  ["nav", "Breadcrumb, Pagination"],
  ["states", "Empty, Error, Skeleton"],
];

export function Gallery() {
  return (
    <div className="g-shell">
      <a className="g-skip" href="#main">Skip to the components</a>
      <header className="g-top">
        <div className="g-top__brand">
          <span className="g-top__name">Swanomaly</span>
          <span className="g-top__sub">Component library</span>
        </div>
        <Segmented label="Theme" size="sm" name="gallery-theme" defaultValue="ink" options={[{ value: "ink", label: "Ink", icon: "moon" }, { value: "paper", label: "Paper", icon: "sun" }, { value: "vault", label: "Vault", icon: "lock" }]} />
      </header>
      <nav className="g-nav" aria-label="Components">
        <ul>
          {NAV.map(([id, label]) => (
            <li key={id}><a href={`#${id}`}>{label}</a></li>
          ))}
        </ul>
      </nav>
      <main id="main" className="g-main">
        <h1 className="g-h1">Components</h1>
        <p className="g-intro">Core library of the Swanomaly design system. Ink and Paper are the everyday themes; Vault is the dense theme of security screens. Every component below is shown in its states.</p>
        <Overview />
        <Foundations />
        <Buttons />
        <Fields />
        <Toggles />
        <TabsSection />
        <Overlays />
        <Badges />
        <Tables />
        <Stats />
        <Chain />
        <Navigation />
        <States />
      </main>
    </div>
  );
}
