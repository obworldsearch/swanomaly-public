"use client";
// A whole address with a copy button. The first and last six characters stand out against the middle: they are what to
// compare against clipboard hijacking (§17.9). The full value is in the title and in the text screen readers read.
import { Icon, useCopy } from "@swanomaly/ui/components";

export function AddressLine({ value, kind = "address", className }: { value: string; kind?: string; className?: string }) {
  const { state, copy } = useCopy(value);
  return (
    <div className={`ex-addr ${className ?? ""}`} data-copy-state={state}>
      <code className="ex-addr__text" title={value}>
        <strong>{value.slice(0, 6)}</strong>
        {value.slice(6, -6)}
        <strong>{value.slice(-6)}</strong>
      </code>
      <button type="button" className="swn-hash__copy ex-addr__copy" onClick={copy} aria-label={`Copy ${kind} ${value}`}>
        <Icon name={state === "copied" ? "check" : "copy"} size={16} />
      </button>
      <span className="ex-addr__status" role="status">
        <span aria-hidden="true">{state === "copied" ? "Copied" : state === "failed" ? "Copy failed" : ""}</span>
        <span className="sr-only">{state === "copied" ? `${kind} copied to clipboard` : state === "failed" ? `Could not copy the ${kind}` : ""}</span>
      </span>
    </div>
  );
}
