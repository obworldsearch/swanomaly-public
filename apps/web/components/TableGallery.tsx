// The seven launch tables as a gallery: one card each, in the colour of its family, with a drawing of what it simulates, the data its small
// model learns from (with the credit and the non-endorsement line) and, when the API answers, the state of that model. The tables are equal:
// each is drawn one block in seven. Every figure on a card is either a fixed fact of the launch set or read from the API.
import type { Ai } from "@swanomaly/sdk";

import { ModelBadge } from "@/components/ModelBits";
import { TableGlyph } from "@/components/TableGlyph";
import { modelView } from "@/lib/ai";
import { GROUP_SHORT, groupOfTable } from "@/lib/scene";
import { LAUNCH_TABLES, type TaskKind } from "@/lib/site";

const TASK_LABEL: Record<TaskKind, string> = {
  event: "Predicts an event",
  vetting: "Vets candidates",
  correlation: "Finds a correlation",
};

export function TableGallery({ ai }: { ai: Ai | null }) {
  const share = (100 / LAUNCH_TABLES.length).toFixed(1);
  return (
    <ul className="tg" role="list">
      {LAUNCH_TABLES.map((t) => {
        const g = groupOfTable(t.id);
        const view = modelView(t.code, t.id, ai);
        return (
          <li key={t.code} className={`tg-card reveal fam-${g ?? "none"}`}>
            <div className="tg-art">
              <TableGlyph tableId={t.id} />
              <span className="tg-fam">{g ? GROUP_SHORT[g] : "Table"}</span>
            </div>
            <p className="tg-code">{t.code}</p>
            <h3 className="tg-name">{t.name}</h3>
            <p className="tg-sim">{t.simulates}</p>
            <dl className="tg-meta">
              <div>
                <dt>Drawn</dt>
                <dd>1 block in {LAUNCH_TABLES.length}</dd>
              </div>
              <div>
                <dt>Real data</dt>
                <dd>{t.source}</dd>
              </div>
              <div>
                <dt>Its AI</dt>
                <dd>{t.task ? TASK_LABEL[t.task] : "Learns"}</dd>
              </div>
            </dl>
            <ModelBadge view={view} />
            <details className="tg-more">
              <summary>What its AI learns, and the credit</summary>
              <p>Its small model learns {t.learns}.</p>
              <p className="tg-credit">{t.credit}</p>
            </details>
          </li>
        );
      })}
      <li className="tg-card tg-note reveal">
        <p className="tg-code">Equal weight</p>
        <h3 className="tg-name">One block in {LAUNCH_TABLES.length}, for each</h3>
        <p className="tg-sim">
          Every table starts at the same weight: each is drawn {share} % of the time, and every miner works on the same table for a block. A sponsor can add at most 5 % of the draw to one table, and 40 % in total.
        </p>
      </li>
    </ul>
  );
}
