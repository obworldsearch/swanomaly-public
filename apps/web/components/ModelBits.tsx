// Small shared pieces for showing a model's state: a badge with an icon and a word (never colour alone) and the diverging meter of a skill.
import { skillLabel, skillPercent, verdict, type ModelView } from "@/lib/ai";

const LABEL: Record<ModelView["phase"], string> = {
  unknown: "Status unknown",
  waiting: "Training, not scored yet",
  open: "Window open",
  closed: "Scored",
};

export function ModelBadge({ view }: { view: ModelView }) {
  const text = view.phase === "closed" ? `Last window ${skillLabel(view.closed)}` : LABEL[view.phase];
  return (
    <span className={`mb mb-${view.phase}${view.phase === "closed" ? ` mb-${verdict(view.closed)}` : ""}`}>
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">
        {view.phase === "closed" ? (
          <path d="M3 8.5 6.5 12 13 4.5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        ) : view.phase === "unknown" ? (
          <path d="M3 8h10" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        ) : (
          <circle cx="8" cy="8" r="4.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeDasharray="2.2 2.4" />
        )}
      </svg>
      {text}
    </span>
  );
}

/**
 * The meter of a skill: the middle is the constant guess (skill zero), to the right the model beat it, to the left it did not. The scale is
 * the largest absolute skill shown, never smaller than 20 %, so a small value stays small. A model without a score has an empty dashed track.
 */
export function SkillMeter({ view, scale = 20 }: { view: ModelView; scale?: number }) {
  const p = view.phase === "closed" ? skillPercent(view.closed) : null;
  const span = Math.max(scale, Math.abs(p ?? 0));
  const half = p === null ? 0 : (Math.abs(p) / span) * 48;
  const label = p === null ? "No score yet" : `Skill ${skillLabel(view.closed)} against the constant guess`;
  return (
    <svg className="meter" viewBox="0 0 200 22" role="img" aria-label={label} focusable="false">
      <rect className={p === null ? "meter-track is-empty" : "meter-track"} x="2" y="8" width="196" height="6" rx="3" />
      <line className="meter-zero" x1="100" y1="3" x2="100" y2="19" />
      {p !== null ? <rect className={`meter-fill ${p > 0 ? "is-better" : "is-worse"}`} x={p >= 0 ? 100 : 100 - half * 2} y="7" width={Math.max(2, half * 2)} height="8" rx="3" /> : null}
    </svg>
  );
}
