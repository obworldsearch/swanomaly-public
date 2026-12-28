// Layout and small building blocks of the desktop screens, on top of the shared component library (@swanomaly/ui/components).
import { type ReactNode, useEffect, useRef, useState } from "react";

import { Banner, Button, Icon, type IconName } from "@swanomaly/ui/components";

import { type SceneSpec, Stage } from "@swanomaly/ui/stage";

import { explainError } from "./advice.ts";

/** A screen: title, one sentence about it, actions, then the content. With a `scene`, the title stands in front of it. */
export function Page({ title, subtitle, actions, children, scene, sceneKey }: { title: string; subtitle?: ReactNode; actions?: ReactNode; children: ReactNode; scene?: SceneSpec; sceneKey?: string }) {
  const head = (
    <header className="dk-head">
      <div className="dk-head__text">
        <h1 className="dk-h1" tabIndex={-1} data-page-title="">
          {title}
        </h1>
        {subtitle ? <p className="dk-sub">{subtitle}</p> : null}
      </div>
      {actions ? <div className="dk-head__actions">{actions}</div> : null}
    </header>
  );
  return (
    <div className="dk-page">
      {scene ? (
        <Stage scene={scene} sceneKey={sceneKey} size="band" className="dk-band">
          {head}
        </Stage>
      ) : null}
      <div className="dk-body">
        {scene ? null : head}
        {children}
      </div>
    </div>
  );
}

/** A part of a screen, opened by a hairline. `title` is a level-2 heading. */
export function Card({ title, description, actions, children, className = "", as: As = "section", testId, tone }: { title?: string; description?: ReactNode; actions?: ReactNode; children?: ReactNode; className?: string; as?: "section" | "div" | "article"; testId?: string; tone?: "warning" | "danger" | "info" }) {
  return (
    <As className={`dk-card ${className}`} data-testid={testId} data-tone={tone}>
      {title || actions ? (
        <div className="dk-card__head">
          <div className="dk-card__titles">
            {title ? <h2 className="dk-card__title">{title}</h2> : null}
            {description ? <p className="dk-card__desc">{description}</p> : null}
          </div>
          {actions ? <div className="dk-card__actions">{actions}</div> : null}
        </div>
      ) : null}
      {children}
    </As>
  );
}

/** The dense, dark surface of the security screens (wallet, recovery phrase). In Ink it is the page itself; in Paper it is a dark panel. */
export function Vault({ children, className = "", label = "Secure area" }: { children: ReactNode; className?: string; label?: string }) {
  return (
    <div data-theme="vault" className={`dk-vault ${className}`} aria-label={label} role="group">
      {children}
    </div>
  );
}

/** A definition list of labelled values (review rows, device figures). */
export function Facts({ rows, className = "" }: { rows: Array<{ label: string; value: ReactNode; mono?: boolean; strong?: boolean }>; className?: string }) {
  return (
    <dl className={`dk-facts ${className}`}>
      {rows.map((r) => (
        <div key={r.label} className="dk-facts__row" data-strong={r.strong || undefined}>
          <dt>{r.label}</dt>
          <dd data-mono={r.mono || undefined}>{r.value}</dd>
        </div>
      ))}
    </dl>
  );
}

/**
 * Something failed: what happened and what to do, never the raw text. The core's own message sits one click away under
 * "Technical detail" for support. `action` is typically a retry button.
 */
export function ErrorNote({ error, action, tone = "danger" }: { error: unknown; action?: ReactNode; tone?: "danger" | "warning" }) {
  const a = explainError(error);
  return (
    <Banner tone={tone} title={a.title} action={action}>
      {a.todo}
      {a.detail ? (
        <details className="dk-tech">
          <summary>Technical detail</summary>
          <code>{a.detail}</code>
        </details>
      ) : null}
    </Banner>
  );
}

/** Steps in a row: done, current and next, with the numbers in text so colour is never alone. */
export function Steps({ steps, current, label }: { steps: ReadonlyArray<{ id: string; label: string }>; current: number; label: string }) {
  return (
    <ol className="dk-steps" aria-label={label}>
      {steps.map((s, i) => (
        <li key={s.id} className="dk-steps__item" data-state={i < current ? "done" : i === current ? "current" : "next"} aria-current={i === current ? "step" : undefined}>
          <span className="dk-steps__mark" aria-hidden="true">
            {i < current ? <Icon name="check" size={16} /> : i + 1}
          </span>
          <span className="dk-steps__label">{s.label}</span>
          <span className="swn-sr">{i < current ? ", done" : i === current ? ", current step" : ""}</span>
        </li>
      ))}
    </ol>
  );
}

/** A figure with its caption, for the dense places. `null` is shown as unknown, never as 0. */
export function Figure({ label, value, unit, wide }: { label: string; value: ReactNode | null; unit?: string; wide?: boolean }) {
  return (
    <div className="dk-fig" data-wide={wide || undefined}>
      <dt>{label}</dt>
      <dd data-unknown={value === null || undefined}>
        {value === null ? (
          <>
            <span aria-hidden="true">{"—"}</span>
            <span className="swn-sr">Not reported</span>
          </>
        ) : (
          <>
            {value}
            {unit ? <span className="dk-fig__unit">{unit}</span> : null}
          </>
        )}
      </dd>
    </div>
  );
}

/** A short line with an icon: a reason, a hint, a health sentence. */
export function Note({ icon = "info", tone = "neutral", children, testId }: { icon?: IconName; tone?: "neutral" | "warning" | "info" | "danger"; children: ReactNode; testId?: string }) {
  return (
    <p className="dk-note" data-tone={tone} data-testid={testId}>
      <Icon name={icon} size={16} />
      <span>{children}</span>
    </p>
  );
}

/** The seal-press confirmation (§17.2): hold the button until the ring closes. Space and Enter hold it too. */
export function SealPress({ label, onPress, disabled, hint = "Press and hold" }: { label: string; onPress: () => void; disabled?: boolean; hint?: string }) {
  const HOLD_MS = 1200;
  const [progress, setProgress] = useState(0);
  const start = useRef<number | null>(null);
  const frame = useRef<number | null>(null);
  const done = useRef(onPress);
  done.current = onPress;

  const stop = () => {
    start.current = null;
    if (frame.current !== null) cancelAnimationFrame(frame.current);
    frame.current = null;
    setProgress(0);
  };
  const tick = () => {
    if (start.current === null) return;
    const p = Math.min(1, (performance.now() - start.current) / HOLD_MS);
    setProgress(p);
    if (p >= 1) {
      stop();
      done.current();
    } else frame.current = requestAnimationFrame(tick);
  };
  const begin = () => {
    if (disabled || start.current !== null) return;
    start.current = performance.now();
    frame.current = requestAnimationFrame(tick);
  };
  useEffect(() => stop, []);

  const r = 14;
  const c = 2 * Math.PI * r;
  return (
    <button
      type="button"
      className="dk-press"
      disabled={disabled}
      aria-describedby="dk-press-hint"
      onPointerDown={begin}
      onPointerUp={stop}
      onPointerLeave={stop}
      onKeyDown={(e) => {
        if (e.key === " " || e.key === "Enter") {
          e.preventDefault();
          if (!e.repeat) begin();
        }
      }}
      onKeyUp={stop}
      onBlur={stop}
    >
      <svg width="32" height="32" viewBox="0 0 36 36" aria-hidden="true" focusable="false">
        <circle cx="18" cy="18" r={r} fill="none" stroke="currentColor" strokeOpacity="0.3" strokeWidth="3" />
        <circle cx="18" cy="18" r={r} fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" strokeDasharray={c} strokeDashoffset={c * (1 - progress)} transform="rotate(-90 18 18)" />
      </svg>
      <span className="dk-press__text">
        <span>{label}</span>
        <span className="dk-press__hint" id="dk-press-hint">
          {hint}
        </span>
      </span>
    </button>
  );
}

/** A confirmation that stays a moment, announced politely. */
export function Saved({ children }: { children: ReactNode }) {
  return (
    <p role="status" className="dk-saved">
      <Icon name="check-circle" size={16} />
      <span>{children}</span>
    </p>
  );
}

/** Shows `children` for a skeleton-sized block while data is not there yet. */
export function Loading({ label = "Loading", height = 160 }: { label?: string; height?: number }) {
  return (
    <div role="status" aria-busy="true" className="dk-loading" style={{ blockSize: height }}>
      <span className="swn-sr">{label}</span>
      <span className="swn-skeleton dk-loading__bar" data-shape="block" aria-hidden="true" />
    </div>
  );
}

export { Button };
