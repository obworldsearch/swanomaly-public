// One AI model: its network drawn with its real weights, the same weights as a wall of cells, its exam, its reserves and its lessons.
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { fetchAiHistory } from "@swanomaly/sdk/ai-history";
import { Stage } from "@swanomaly/ui/stage";
import { simByCode, simOf } from "@swanomaly/ui/stage/sims";

import { Draw } from "@/components/Draw";
import { AiModelPanel } from "@/components/ai-detail";
import { AiLiveProvider } from "@/components/ai-live";
import { ModelBlocks } from "@/components/ModelBlocks";
import { LoadError } from "@/components/Phase";
import { Kv, Stat, Strip } from "@/components/ui";
import { brierText, closesAtOf, networkKind, skillNumber } from "@/lib/ai";
import { borrowedOf, learnsOf, SHARED_RESERVES } from "@/lib/ai-tables";
import { api, publicApiBase, serverFetch } from "@/lib/api";
import { chainPack } from "@/lib/chain-index";
import { readModels } from "@/lib/models";
import { count, share } from "@/lib/view";

import "@/components/ai.css";

export const dynamic = "force-dynamic";

export async function generateMetadata({ params }: { params: Promise<{ code: string }> }): Promise<Metadata> {
  const code = (await params).code.toUpperCase();
  const s = simByCode(code);
  return { title: `${s?.name ?? code}, AI model` };
}

/** The weights as squares: size of the square for the strength, pale for positive, blue for negative. One path per sign. */
function wall(weights: readonly number[], cols: number): { p: string; n: string; rows: number } {
  const most = weights.reduce((m, w) => Math.max(m, Math.abs(w)), 0) || 1;
  let p = "";
  let n = "";
  weights.forEach((w, i) => {
    const r = 0.06 + 0.4 * Math.sqrt(Math.abs(w) / most);
    const x = (i % cols) + 0.5 - r;
    const y = Math.floor(i / cols) + 0.5 - r;
    const d = `M${x.toFixed(3)} ${y.toFixed(3)}h${(2 * r).toFixed(3)}v${(2 * r).toFixed(3)}h${(-2 * r).toFixed(3)}Z`;
    if (w < 0) n += d;
    else p += d;
  });
  return { p, n, rows: Math.ceil(weights.length / cols) };
}

export default async function ModelPage({ params }: { params: Promise<{ code: string }> }) {
  const code = (await params).code;
  const client = api();
  const base = publicApiBase();
  const [ai, read, tables, chainId, history, pack] = await Promise.all([
    client.ai().catch(() => null),
    readModels(),
    client.tables().catch(() => []),
    client
      .network()
      .then((n) => n.node?.chain_id ?? null)
      .catch(() => null),
    fetchAiHistory(process.env.SWANOMALY_API ?? base, serverFetch),
    chainPack().catch(() => null),
  ]);
  if (!ai) {
    return (
      <div className="ex-main ex-stack">
        <h1 className="t-headline">{code.toUpperCase()}</h1>
        <LoadError title="The model did not load" headingLevel={2}>
          The explorer could not reach the public API. Reload the page to try again.
        </LoadError>
      </div>
    );
  }
  const m = ai.models.find((x) => x.code === code.toUpperCase() || String(x.table_id) === code);
  if (!m) notFound();
  const net = networkKind(chainId === null ? null : { node: { chain_id: chainId } });
  const main = net === null || net === "mainnet";
  const table = tables.find((t) => t.table_id === m.table_id);
  const sim = simOf(m.table_id, table ?? { code: m.code, name: m.code });
  const w = read?.models.find((x) => x.model.table_id === m.table_id) ?? null;
  const paused = !m.training_only && table !== undefined && table.status !== "active";
  const open = m.open_window;
  const skill = skillNumber(open);
  const learns = main ? learnsOf(m.code) : undefined;
  const lent = main ? borrowedOf(m.code) : undefined;
  const first = w ? w.weights.slice(0, Math.max(1, w.hidden) * w.dim) : [];
  const cells = w && first.length ? wall(first, w.hidden ? w.dim : Math.min(16, w.dim)) : null;
  const cols = w ? (w.hidden ? w.dim : Math.min(16, w.dim)) : 0;
  const registry = tables.map(({ table_id, code: c, name }) => ({ table_id, code: c, name }));
  return (
    <>
      <Stage
        scene={w ? { kind: "model", weights: { dim: w.dim, hidden: w.hidden, weights: w.weights } } : { kind: "haze" }}
        sceneKey={`model-${m.table_id}-${w?.hash ?? ""}`}
        {...(w ? { hint: `${count(w.dim)} inputs${w.hidden ? `, ${count(w.hidden)} hidden units` : ""}, 1 answer, ${count(w.weights.length)} weights. All real, read at block ${count(read!.height)}.` } : {})}
      >
        <p className="v-over">
          {m.code}, the model of {sim.name.toLowerCase()}
          {main ? "" : `, ${net} data`}
        </p>
        <h1 className="v-h1 is-sm">{main && sim.question ? sim.question : sim.name}</h1>
        {learns ? <p className="v-lede">{learns.learns}</p> : null}
        {m.training_only ? null : (
          <div className="v-btns">
            <Link className="v-btn" href={`/tables/${m.code}`}>
              The simulation that feeds it
            </Link>
          </div>
        )}
      </Stage>
      <section className="v-sec is-tight">
        <Strip label="Model at a glance">
          <Stat value={count(m.version)} label="lessons received" />
          <Stat value={skill === null ? "None yet" : `${skill >= 0 ? "+" : "\u2212"}${share(Math.abs(skill))}`} label="skill so far, provisional" />
          <Stat value={brierText(open?.brier)} label="error of the model" />
          <Stat value={brierText(open?.baseline_brier)} label="error of the constant guess" />
          <Stat value={count(open?.scored_runs ?? 0)} label="answers marked in this exam" />
        </Strip>
      </section>
      <section className="v-sec is-tight">
        <div className="v-cols">
          <div className="v-c6">
            <h2 className="v-h3">Its weights</h2>
            {cells ? (
              <>
                <p className="v-small v-faint">{w!.hidden ? "Each row is a hidden unit, each column an input." : "One weight per input."} Pale raises the answer, blue lowers it. A larger square is a stronger weight.</p>
                <Draw
                  className="v-cells v-gap-s"
                  box={`0 0 ${cols} ${cells.rows}`}
                  stretch={false}
                  label={`${count(first.length)} weights, ${count(first.filter((x) => x < 0).length)} of them negative`}
                  shapes={[
                    ["path", { className: "p", d: cells.p }],
                    ["path", { className: "n", d: cells.n }],
                  ]}
                />
              </>
            ) : (
              <p className="v-dim">The weights did not load. Reload the page to try again.</p>
            )}
          </div>
          <div className="v-c6">
            <h2 className="v-h3">Details</h2>
            <Kv
              rows={[
                ["One lesson", `${count(m.k)} records to learn from, ${count(m.h)} held out`],
                open && ["Exam window", `Closes at block ${count(closesAtOf(open.window, ai.window_blocks))}`],
                ["Last final grade", m.last_frozen ? (skillNumber(m.last_frozen) === null ? "Not graded" : share(skillNumber(m.last_frozen)!)) : "None yet"],
                ["Task version", String(m.task_version)],
                ["Fed by", m.training_only ? "Every block. Never mined" : paused ? "Nothing now: its simulation left the draw" : `Blocks won on ${sim.name.toLowerCase()}`],
                w && ["Model hash", w.hash, true],
              ]}
            />
          </div>
        </div>
      </section>
      <div className="v-sec is-tight v-in ai-main">
        <AiLiveProvider apiBase={base} ai={ai} history={history} tables={tables} netChainId={chainId}>
          <AiModelPanel tableId={m.table_id} code={m.code} />
        </AiLiveProvider>
      </div>
      <section className="v-sec is-tight">
        <div className="v-cols">
          <div className="v-c6">
            <h2 className="v-h3">What it is not</h2>
            <p>{lent ? lent.notThis : "A measurement of learning. It is not a forecast service and it confirms nothing."}</p>
            <ul className="v-more-list v-gap-s">
              {[...(lent?.reserves ?? []), ...SHARED_RESERVES].map((r) => (
                <li key={r}>{r}</li>
              ))}
            </ul>
            {learns ? (
              <>
                <h2 className="v-h3 v-gap-s">Data credit</h2>
                <p className="v-dim v-small">{learns.credit}</p>
              </>
            ) : null}
          </div>
          <div className="v-c6">
            <h2 className="v-h3">Latest lessons</h2>
            {m.training_only ? (
              <p className="v-dim">This model gets one lesson at every block, whatever simulation was drawn.</p>
            ) : pack ? (
              <ModelBlocks pack={pack} registry={registry} table={m.table_id} />
            ) : (
              <p className="v-dim">The blocks did not load. Reload the page to try again.</p>
            )}
          </div>
        </div>
      </section>
    </>
  );
}
