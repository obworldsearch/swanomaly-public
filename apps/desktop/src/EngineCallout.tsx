// What engine mines the table in front of the person, said calmly: the card, the processor, or "no GPU engine for this computer"
// (a normal case, never an error). Used on the dashboard and in the Devices screen; the sentences come from engine-view.ts.
import { Icon } from "@swanomaly/ui/components";

import type { EngineView } from "./engine-view.ts";

export function EngineCallout({ view, testId = "engine" }: { view: EngineView; testId?: string }) {
  const icon = view.tone === "warning" ? "alert" : view.tone === "live" ? "check-circle" : "info";
  return (
    <div className="dk-engine" data-tone={view.tone} data-kind={view.kind} data-testid={testId}>
      <Icon name={icon} size={20} />
      <div className="dk-engine__text">
        <p className="dk-engine__head">
          <span className="dk-engine__label">{view.label}</span>
          {view.headline}
        </p>
        <p className="dk-engine__detail">{view.detail}</p>
        {view.todo ? <p className="dk-engine__todo">{view.todo}</p> : null}
      </div>
    </div>
  );
}
