"use client";
// A command or a value to copy: a monospace block with a labelled copy button that confirms in text, in the
// icon and through a live region (the `useCopy` of the component library, the same one the Hash component uses).
// Without script the text is still selectable and the button is simply absent.
import { Icon, useCopy } from "@swanomaly/ui/components";

export function CodeBlock({ children, label, copyLabel, wrap = false }: { children: string; label?: string; copyLabel?: string; wrap?: boolean }) {
  const { state, copy } = useCopy(children);
  const name = copyLabel ?? label ?? "command";
  return (
    <figure className={`code${wrap ? " is-wrap" : ""}`} data-copy-state={state}>
      <figcaption className="code-head">
        <span>{label ?? "Command"}</span>
        <button type="button" className="code-copy" onClick={copy} aria-label={`Copy ${name}`}>
          <Icon name={state === "copied" ? "check" : "copy"} size={16} />
          <span aria-hidden="true">{state === "copied" ? "Copied" : state === "failed" ? "Copy failed" : "Copy"}</span>
        </button>
        <span className="sr-only" role="status">
          {state === "copied" ? `Copied ${name}` : state === "failed" ? "Copy failed" : ""}
        </span>
      </figcaption>
      <pre tabIndex={0}>
        <code>{children}</code>
      </pre>
    </figure>
  );
}
