// Small shared pieces for showing a model's state: a badge with an icon and a word (never colour alone) and the diverging meter of a skill.
import { Mark, Meter } from "@/components/Drawings";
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
      <Mark phase={view.phase} />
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
  return <Meter label={label} skill={p} half={half} />;
}
