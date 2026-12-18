"use client";
// The read-only terminal screen; the commands live in lib/terminal.ts.
import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";

import { createClient } from "@swanomaly/sdk";

import { type Line, run } from "@/lib/terminal";

/** Lines kept on screen; a long `verify all` must not grow the page without end. */
const KEPT = 2000;


type Row = Line & { id: number };

export function Terminal({ apiBase, initial = "" }: { apiBase: string; initial?: string }) {
  const [rows, setRows] = useState<Row[]>([
    { id: 0, text: "Read-only terminal on public chain data. Type help.", tone: "muted" },
  ]);
  const [input, setInput] = useState(initial);
  const [busy, setBusy] = useState(false);
  const history = useRef<string[]>([]);
  const cursor = useRef(0);
  const abort = useRef<AbortController | null>(null);
  const nextId = useRef(1);
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "nearest" });
  }, [rows]);
  // Leaving the page ends a running command.
  useEffect(() => () => abort.current?.abort(), []);

  const print = (line: Line) => {
    const id = nextId.current++;
    setRows((all) => [...all.slice(-(KEPT - 1)), { ...line, id }]);
  };

  async function submit(event: FormEvent) {
    event.preventDefault();
    const command = input.trim();
    if (!command || busy) return;
    history.current.push(command);
    cursor.current = history.current.length;
    setInput("");
    if (command.toLowerCase() === "clear") {
      setRows([]);
      return;
    }
    print({ text: `> ${command}` });
    setBusy(true);
    abort.current = new AbortController();
    const client = createClient({ baseUrl: apiBase });
    try {
      await run(command, { client, print, signal: abort.current.signal });
    } finally {
      setBusy(false);
    }
  }

  function keys(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Escape") abort.current?.abort();
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    const step = event.key === "ArrowUp" ? -1 : 1;
    cursor.current = Math.min(history.current.length, Math.max(0, cursor.current + step));
    setInput(history.current[cursor.current] ?? "");
  }

  return (
    <div className="ex-term card">
      <div role="log" aria-label="Terminal output" tabIndex={0} className="ex-term__log">
        {rows.map((r) => (
          <div key={r.id} className="ex-term__row" data-tone={r.tone}>
            {r.text}
          </div>
        ))}
        <div ref={end} />
      </div>
      <form onSubmit={submit} className="ex-term__form">
        <span className="ex-term__prompt" aria-hidden="true">&gt;</span>
        <label htmlFor="command" className="sr-only">
          Command
        </label>
        <input
          id="command"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={keys}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          placeholder="help"
          className="ex-term__input"
        />
        {busy ? (
          <button type="button" onClick={() => abort.current?.abort()} className="swn-btn" data-variant="secondary" data-size="md">
            <span className="swn-btn__label">Stop</span>
          </button>
        ) : (
          <button type="submit" className="swn-btn" data-variant="primary" data-size="md">
            <span className="swn-btn__label">Run</span>
          </button>
        )}
      </form>
    </div>
  );
}
