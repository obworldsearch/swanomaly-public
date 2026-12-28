// Seal Collection (§17.3): the seals of the blocks this wallet mined, rebuilt from public chain data, with PNG, SVG and A3 poster exports.
import { type SceneSpec, simOf } from "@swanomaly/ui/stage";
import { useEffect, useMemo, useState } from "react";

import { t } from "@swanomaly/i18n";
import { FAMILY_NAMES, utc } from "@swanomaly/ui";
import { Button, Dialog, EmptyState, Hash } from "@swanomaly/ui/components";
import { WaxSeal, sealMarkup } from "@swanomaly/ui/react";

import { type EarningsData, commands, message } from "./commands.ts";
import { useLive } from "./live.tsx";
import { fileName, pngBase64, posterSvg, standaloneSvg } from "./seal-export.ts";
import { ErrorNote, Loading, Page, Saved } from "./ui.tsx";

type Mined = EarningsData["rewards"]["blocks"][number] & { family: string };

function SealDetail({ b, onClose }: { b: Mined; onClose: () => void }) {
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const raw = (size: number) => sealMarkup(b.hash, b.height, b.table_id, size, `x${b.height}`) ?? "";
  const date = utc(b.timestamp).slice(0, 10);
  const save = (p: Promise<{ path: string }>) => p.then((r) => setSaved(r.path)).catch((e: unknown) => setError(message(e)));
  return (
    <Dialog open onClose={onClose} title={t("desktop.seals.detail", { height: b.height })} description={t("desktop.seals.minted", { height: b.height.toLocaleString("en-US"), date, family: b.family })} size="md" footer={<Button variant="primary" onClick={onClose}>{t("common.close")}</Button>}>
      <div className="dk-seal-detail">
        <div className="dk-seal-detail__seal">
          <WaxSeal hash={b.hash} height={b.height} tableId={b.table_id} size={320} />
        </div>
        <Hash value={b.hash} kind="block" />
        <div className="dk-row dk-row--wrap">
          <Button variant="secondary" size="sm" onClick={() => void save(pngBase64(raw(2048), 2048).then((base64) => commands.exportFile({ name: fileName("swanomaly-seal", b.height) + ".png", base64 })))}>
            {t("desktop.seals.exportPng")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => void save(commands.exportFile({ name: fileName("swanomaly-seal", b.height) + ".svg", text: standaloneSvg(raw(1024), 1024) }))}>
            {t("desktop.seals.exportSvg")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => void save(commands.exportFile({ name: fileName("swanomaly-seal-poster-a3", b.height) + ".svg", text: posterSvg(raw(1024), { height: b.height, date, family: b.family }) }))}>
            {t("desktop.seals.exportPoster")}
          </Button>
        </div>
        <p className="dk-muted">{t("desktop.seals.posterNote")}</p>
        {saved ? <Saved>{t("desktop.seals.exported", { path: saved })}</Saved> : null}
        {error ? <ErrorNote error={error} /> : null}
      </div>
    </Dialog>
  );
}

export function SealsScreen() {
  const L = useLive();
  const data = L.earnings;
  const [open, setOpen] = useState<Mined | null>(null);
  useEffect(() => {
    // The collection reads the same chain data as the earnings.
    L.reloadEarnings();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const mined: Mined[] = useMemo(() => {
    if (!data) return [];
    const family = new Map(data.tables.map((x) => [x.table_id, FAMILY_NAMES[x.family] ?? x.family]));
    return data.rewards.blocks.map((b) => ({ ...b, family: family.get(b.table_id) ?? String(b.table_id) }));
  }, [data]);
  // The blocks this wallet won, as cubes on one chain, oldest first.
  const scene: SceneSpec = useMemo(
    () =>
      mined.length === 0
        ? { kind: "haze" }
        : { kind: "chain", blocks: mined.slice(0, 18).reverse().map((b) => ({ h: b.height, g: simOf(b.table_id).group, id: b.table_id, name: simOf(b.table_id).name, shares: 0, when: utc(b.timestamp).slice(0, 10) })) },
    [mined],
  );
  useEffect(() => {
    const pick = (e: Event) => setOpen(mined.find((b) => b.height === (e as CustomEvent<number>).detail) ?? null);
    window.addEventListener("swanomaly:seal", pick);
    return () => window.removeEventListener("swanomaly:seal", pick);
  }, [mined]);
  return (
    <Page title={t("desktop.seals.title")} subtitle={t("desktop.seals.intro")} scene={scene} sceneKey={`${mined.length}:${mined[0]?.height ?? 0}`}>
      {L.earningsError && !data ? <ErrorNote tone="warning" error={L.earningsError} action={<Button variant="secondary" size="sm" onClick={L.reloadEarnings}>Try again</Button>} /> : null}
      {!data && !L.earningsError ? <Loading label={t("common.loading")} height={240} /> : null}
      {data && mined.length === 0 ? (
        <EmptyState title="No seal yet" icon="cube" headingLevel={2}>
          {t("desktop.seals.empty")}
        </EmptyState>
      ) : null}
      {data && mined.length > 0 ? (
        <>
          <p className="dk-eyebrow">{t("desktop.seals.count", { count: mined.length })}</p>
          <ul className="dk-seals">
            {mined.map((b) => (
              <li key={b.height}>
                <button type="button" onClick={() => setOpen(b)} className="dk-seal-card">
                  <span className="swn-sr">{t("desktop.seals.open", { height: b.height })}.</span>
                  <WaxSeal hash={b.hash} height={b.height} tableId={b.table_id} size={160} light={false} />
                  <span className="dk-seal-card__height tabular">{b.height.toLocaleString("en-US")}</span>
                  <span className="dk-seal-card__meta">
                    {utc(b.timestamp).slice(0, 10)} · {b.family}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </>
      ) : null}
      {open ? <SealDetail b={open} onClose={() => setOpen(null)} /> : null}
    </Page>
  );
}
