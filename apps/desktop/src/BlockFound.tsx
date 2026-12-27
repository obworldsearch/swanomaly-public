// Block found (premium direction, signature moment 6): a light sweep over a card with the new block's seal and details.
// No sound unless the user turned the chime on; no motion with reduced motion; Escape or the button closes it, focus returns
// to where it was. With the celebration turned off in Settings, or when blocks come quickly, a toast says the same in one
// line, covers no control and closes by itself.
import { useEffect } from "react";

import { useTween, WaxSeal } from "@swanomaly/ui/react";
import { Badge, Button, Hash, Toast, ToastRegion } from "@swanomaly/ui/components";
import { utc } from "@swanomaly/ui";

import { ModelLattice } from "./ai-parts.tsx";
import { modelOf, stepsText } from "./ai-view.ts";
import { type BlockEvent, type Prefs, effects } from "./celebration.ts";
import { useReducedMotion } from "./hooks.ts";
import { useLive } from "./live.tsx";
import { familyColor, tableInfo } from "./table-view.ts";

/** How long the one-line notice stays. */
const TOAST_MS = 8_000;

/** Two soft notes through the Web Audio API: nothing to download, nothing played unless the user asked for it. */
function chime(): void {
  try {
    const Ctx = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctx) return;
    const ctx = new Ctx();
    const gain = ctx.createGain();
    gain.gain.value = 0.0001;
    gain.connect(ctx.destination);
    const now = ctx.currentTime;
    [523.25, 783.99].forEach((hz, i) => {
      const osc = ctx.createOscillator();
      osc.type = "sine";
      osc.frequency.value = hz;
      osc.connect(gain);
      osc.start(now + i * 0.18);
      osc.stop(now + i * 0.18 + 0.9);
    });
    gain.gain.exponentialRampToValueAtTime(0.08, now + 0.05);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 1.2);
    window.setTimeout(() => void ctx.close(), 1600);
  } catch {
    /* no audio device: the celebration is silent */
  }
}

export function BlockFound({ block, prefs, onClose, onSeals }: { block: BlockEvent; prefs: Prefs; onClose: () => void; onSeals: () => void }) {
  const reduced = useReducedMotion();
  const fx = effects(prefs, reduced);
  const height = useTween(block.height, reduced ? 0 : 900);
  const info = tableInfo([block.tableId, 1]);
  const L = useLive();
  const model = modelOf(L.ai, block.tableId);
  const oneLine = !prefs.celebrate || block.quiet === true;

  useEffect(() => {
    if (!oneLine) return;
    const t = window.setTimeout(onClose, TOAST_MS);
    return () => window.clearTimeout(t);
    // Keyed on the block: `onClose` is a new function at every reading, which would restart the delay for ever.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [block.hash, oneLine]);

  useEffect(() => {
    if (fx.chime) chime();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [block.hash]);

  useEffect(() => {
    // The one-line notice takes no focus: the user keeps typing or clicking where they were.
    if (oneLine) return;
    const before = document.activeElement as HTMLElement | null;
    document.querySelector<HTMLElement>(".dk-celebrate [data-autofocus]")?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      if (e.key === "Tab") {
        // Keep focus inside the card: it holds two buttons.
        const items = Array.from(document.querySelectorAll<HTMLElement>(".dk-celebrate button, .dk-celebrate a[href]"));
        if (items.length === 0) return;
        const first = items[0]!;
        const lastItem = items.at(-1)!;
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault();
          lastItem.focus();
        } else if (!e.shiftKey && document.activeElement === lastItem) {
          e.preventDefault();
          first.focus();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      before?.focus?.();
    };
  }, [onClose, oneLine]);

  if (oneLine) {
    return (
      <ToastRegion label="Block found">
        <Toast tone="success" title={`Block ${block.height.toLocaleString("en-US")} found`} description={info ? `Drawn from ${info.name}. Once confirmed, it adds one training step to that table's AI model.` : undefined} onDismiss={onClose} />
      </ToastRegion>
    );
  }

  return (
    <div className="dk-celebrate" role="dialog" aria-modal="true" aria-labelledby="dk-found-title" data-sweep={fx.sweep || undefined}>
      <div className="dk-celebrate__card" style={info?.family ? { ["--fam" as string]: familyColor(info.family.group) } : undefined}>
        <span className="dk-celebrate__flare" aria-hidden="true" />
        <span className="dk-celebrate__sweep" aria-hidden="true" />
        <div className="dk-celebrate__seal">
          <WaxSeal hash={block.hash} height={block.height} tableId={block.tableId} size={220} light={!reduced} />
        </div>
        <div className="dk-celebrate__body">
          <Badge tone="success" icon="check-circle">
            Block found
          </Badge>
          <h2 className="dk-celebrate__title" id="dk-found-title">
            Block <span className="dk-celebrate__height">{height.toLocaleString("en-US")}</span>
          </h2>
          <p className="dk-celebrate__lead">Your computer found a block. It is added to your seal collection once the network confirms it.</p>
          <div className="dk-celebrate__ai" data-testid="block-ai">
            <div className="dk-celebrate__lattice">
              <ModelLattice pulse={1} group={info?.family?.group ?? null} />
            </div>
            <p>
              <strong>This block also advances an AI model.</strong> Once the network confirms it, it is one training step for the model of {info ? info.name : `table ${block.tableId}`}, computed by full nodes, not by your miner.
              {model ? ` That model has ${stepsText(model.version)} in all, as last read from the network.` : ""}
            </p>
          </div>
          <dl className="dk-celebrate__facts">
            <div>
              <dt>Table</dt>
              <dd>
                <span className="dk-dot" aria-hidden="true" /> {info ? `${info.name} (${info.family?.code ?? info.tableId})` : `Table ${block.tableId}`}
              </dd>
            </div>
            <div>
              <dt>Found</dt>
              <dd>{block.unix ? utc(block.unix) : "Just now"}</dd>
            </div>
            <div>
              <dt>Block hash</dt>
              <dd>
                <Hash value={block.hash} kind="block" />
              </dd>
            </div>
            {block.count > 1 ? (
              <div>
                <dt>This session</dt>
                <dd>{block.count.toLocaleString("en-US")} blocks</dd>
              </div>
            ) : null}
          </dl>
          <div className="dk-celebrate__actions">
            <Button variant="primary" onClick={onClose} data-autofocus="" data-testid="block-close">
              Close
            </Button>
            <Button variant="secondary" onClick={onSeals} iconEnd="arrow-right">
              Open the seal collection
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}
