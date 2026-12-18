"use client";
// The command palette (Ctrl/Cmd + K, or "/" outside a field). A native modal <dialog>: the platform traps focus, makes
// the page inert, closes on Escape and returns focus to what opened it. Inside it a combobox with a listbox (ARIA 1.2):
// focus stays in the input, the arrow keys move the highlighted option, Enter opens it. What a query means and the order
// of the results come from lib/palette.ts.
import { useRouter } from "next/navigation";
import { useEffect, useId, useMemo, useRef, useState } from "react";

import { ApiError, createClient } from "@swanomaly/sdk";
import { Icon, type IconName } from "@swanomaly/ui/components";

import { classify } from "@/lib/format";
import { buildResults, moveActive, type Entry, type PaletteTable } from "@/lib/palette";

import { useChain } from "./ChainProvider";

export const OPEN_EVENT = "ex:palette";

const ICON: Record<Entry["kind"], IconName> = {
  block: "cube",
  transaction: "hash",
  address: "wallet",
  table: "layers",
  page: "arrow-right",
  recent: "clock",
};

export function Palette({ apiBase }: { apiBase: string }) {
  const router = useRouter();
  const chain = useChain();
  const dialog = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const [active, setActive] = useState(0);
  const [tables, setTables] = useState<PaletteTable[]>([]);
  const [resolved, setResolved] = useState<"block" | "transaction" | "none" | undefined>(undefined);
  const base = useId();
  const listId = `${base}-list`;

  // Open and close: the keyboard, the header button, the backdrop.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      const typing = el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable);
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen((o) => !o);
      } else if (e.key === "/" && !typing && !e.ctrlKey && !e.metaKey && !e.altKey && !dialog.current?.open) {
        e.preventDefault();
        setOpen(true);
      }
    };
    const onOpen = () => setOpen(true);
    window.addEventListener("keydown", onKey);
    window.addEventListener(OPEN_EVENT, onOpen);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener(OPEN_EVENT, onOpen);
    };
  }, []);

  useEffect(() => {
    const el = dialog.current;
    if (!el) return;
    if (open && !el.open) {
      el.showModal();
      input.current?.focus();
      input.current?.select();
    }
    if (!open && el.open) el.close();
  }, [open]);

  // The table registry loads the first time the palette opens.
  useEffect(() => {
    if (!open || tables.length > 0) return;
    let live = true;
    createClient({ baseUrl: apiBase })
      .tables()
      .then((t) => {
        if (live) setTables([...new Map(t.map((x) => [x.table_id, x] as const)).values()].map(({ table_id, code, name, family }) => ({ table_id, code, name, family })));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [open, tables.length, apiBase]);

  // A 64-hex value is a block hash or a transaction id: ask the API which.
  useEffect(() => {
    setResolved(undefined);
    const c = classify(q);
    if (c.kind !== "hash") return;
    let live = true;
    const t = setTimeout(async () => {
      const client = createClient({ baseUrl: apiBase });
      try {
        await client.block(c.value);
        if (live) setResolved("block");
      } catch (e) {
        if (!(e instanceof ApiError) || (e.status !== 404 && e.status !== 400)) return;
        try {
          await client.transaction(c.value);
          if (live) setResolved("transaction");
        } catch (e2) {
          if (live && e2 instanceof ApiError && e2.status === 404) setResolved("none");
        }
      }
    }, 180);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [q, apiBase]);

  const recent = useMemo(() => chain.blocks.map((b) => b.height), [chain.blocks]);
  const results = useMemo(() => buildResults(q, { tables, recent, tip: chain.tip, resolved }), [q, tables, recent, chain.tip, resolved]);
  useEffect(() => setActive(0), [q, results.length]);

  const groups = useMemo(() => {
    const out: { name: string; items: { entry: Entry; index: number }[] }[] = [];
    results.forEach((entry, index) => {
      const g = out.find((x) => x.name === entry.group) ?? (out.push({ name: entry.group, items: [] }), out[out.length - 1]!);
      g.items.push({ entry, index });
    });
    return out;
  }, [results]);

  useEffect(() => {
    list.current?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const go = (entry: Entry | undefined) => {
    const target = entry?.href ?? (q.trim() ? `/search?q=${encodeURIComponent(q.trim())}` : null);
    if (!target) return;
    setOpen(false);
    router.push(target);
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => moveActive(a, e.key === "ArrowDown" ? 1 : -1, results.length));
    } else if (e.key === "Home" && e.ctrlKey) {
      setActive(0);
    } else if (e.key === "End" && e.ctrlKey) {
      setActive(Math.max(0, results.length - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      go(results[active]);
    }
  };

  const activeId = results[active] ? `${base}-o-${results[active]!.id}` : undefined;
  const status = q.trim()
    ? results.length === 0
      ? "No result"
      : `${results.length} ${results.length === 1 ? "result" : "results"}`
    : "";

  return (
    <dialog
      ref={dialog}
      className="ex-palette"
      aria-label="Search the explorer"
      onClose={() => {
        setOpen(false);
        setQ("");
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <div className="ex-palette__panel">
        <div className="ex-palette__field">
          <Icon name="search" size={20} className="ex-palette__lens" />
          <input
            ref={input}
            type="text"
            role="combobox"
            aria-expanded={results.length > 0}
            aria-controls={results.length > 0 ? listId : undefined}
            aria-activedescendant={activeId}
            aria-autocomplete="list"
            aria-label="Search by height, hash, address or table"
            placeholder="Height, hash, address or table code"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={onKeyDown}
            autoComplete="off"
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
            enterKeyHint="go"
          />
          <button type="button" className="ex-palette__close" onClick={() => setOpen(false)} aria-label="Esc: close search">
            <kbd aria-hidden="true">Esc</kbd>
            <Icon name="x" size={16} className="ex-palette__x" />
          </button>
        </div>
        <div ref={list} className="ex-palette__results">
          {results.length > 0 ? (
          <div role="listbox" id={listId} aria-label="Results">
          {groups.map((g) => (
            <div key={g.name} role="group" aria-labelledby={`${base}-g-${g.name.replace(/\W/g, "")}`} className="ex-palette__group">
              <p className="ex-palette__heading" id={`${base}-g-${g.name.replace(/\W/g, "")}`}>
                {g.name}
              </p>
              {g.items.map(({ entry, index }) => (
                <div
                  key={entry.id}
                  id={`${base}-o-${entry.id}`}
                  role="option"
                  aria-selected={index === active}
                  data-index={index}
                  data-active={index === active || undefined}
                  className={`ex-palette__option ${entry.fam ?? ""}`}
                  onMouseMove={() => active !== index && setActive(index)}
                  onClick={() => go(entry)}
                >
                  {entry.fam ? <span className="ex-palette__dot" aria-hidden="true" /> : <Icon name={ICON[entry.kind]} size={20} className="ex-palette__icon" />}
                  <span className="ex-palette__text">
                    <span className={entry.mono ? "ex-palette__label is-mono" : "ex-palette__label"}>{entry.label}</span>
                    <span className="ex-palette__hint">{entry.hint}</span>
                  </span>
                  <Icon name="arrow-right" size={16} className="ex-palette__go" />
                </div>
              ))}
            </div>
          ))}
          </div>
          ) : null}
          {results.length === 0 ? (
            <div className="ex-palette__empty">
              <p>Nothing matches “{q.trim()}”.</p>
              <p>Try a block height, a 64-character hash, an address or a table code such as ATM-03. Press Enter to search anyway.</p>
            </div>
          ) : null}
        </div>
        <div className="ex-palette__foot" aria-hidden="true">
          <span><kbd>↑</kbd> <kbd>↓</kbd> move</span>
          <span><kbd>Enter</kbd> open</span>
          <span><kbd>Esc</kbd> close</span>
        </div>
        <p className="sr-only" role="status" aria-live="polite">
          {status}
        </p>
      </div>
    </dialog>
  );
}

/** The header's search field: a link to /search that opens the palette once the page is interactive. */
export function SearchTrigger() {
  return (
    <a
      href="/search"
      className="ex-search"
      aria-haspopup="dialog"
      aria-keyshortcuts="Control+K Meta+K"
      onClick={(e) => {
        if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
        e.preventDefault();
        window.dispatchEvent(new Event(OPEN_EVENT));
      }}
    >
      <Icon name="search" size={16} />
      <span className="ex-search-text">Search height, hash, address…</span>
      <kbd aria-hidden="true">Ctrl K</kbd>
      <span className="sr-only">Search</span>
    </a>
  );
}
