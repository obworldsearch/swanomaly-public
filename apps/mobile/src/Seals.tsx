// Seals (§17.4): the same collection as the desktop app, rebuilt from public chain data (the blocks
// this wallet won), so it survives a reinstall.
import { type ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import { Pressable, Text, View } from "react-native";
import { SvgXml } from "react-native-svg";

import { t } from "@swanomaly/i18n";
import { renderSvg, sealParams } from "@swanomaly/seal";
import { swnm, utc } from "@swanomaly/ui";

import { type MinedBlock, api } from "./api.ts";
import type { Ctx } from "./ctx.ts";
import { DISPLAY, usePalette } from "./theme.ts";
import { Rise } from "./motion.tsx";
import { Alert, Body, Button, Card, H1 } from "./ui.tsx";

function SealImage({ b, size }: { b: MinedBlock; size: number }) {
  const xml = useMemo(() => {
    try {
      return renderSvg(sealParams(b.hash, b.height, b.table_id), size);
    } catch {
      return null;
    }
  }, [b, size]);
  return xml ? <SvgXml xml={xml} width={size} height={size} accessibilityLabel={`Seal of block ${b.height}`} /> : null;
}

export function Seals({ ctx, parts }: { ctx: Ctx; parts?: ReactNode }) {
  const a = useMemo(() => api(ctx.apiBase), [ctx.apiBase]);
  const palette = usePalette();
  const [blocks, setBlocks] = useState<MinedBlock[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<MinedBlock | null>(null);
  const load = useCallback(() => {
    // Blocks won at the hybrid address, and at the classical address of earlier wallets: both are this wallet's.
    Promise.all([a.rewards(ctx.accounts.hybrid.address), a.rewards(ctx.accounts.classical.address)])
      .then(([h, c]) => {
        setBlocks([...new Map([...h.blocks, ...c.blocks].map((b) => [b.height, b])).values()].sort((x, y) => y.height - x.height));
        setError(null);
      })
      .catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  }, [a, ctx.accounts]);
  useEffect(() => {
    load();
    const timer = setInterval(load, 30_000);
    return () => clearInterval(timer);
  }, [load]);
  if (open) {
    return (
      <Rise>
        <H1 scene="seal">{t("mobile.seals.title")}</H1>
        {parts}
        <Card>
          <View style={{ alignItems: "center", gap: 12 }}>
            <SealImage b={open} size={300} />
            <Text style={{ color: palette.text, fontFamily: DISPLAY, fontWeight: "500", fontSize: 26, letterSpacing: -0.6, textAlign: "center" }}>{t("mobile.seals.item", { height: open.height.toLocaleString("en-US"), date: utc(open.timestamp).slice(0, 10) })}</Text>
            <Body muted>{t("mobile.seals.reward", { amount: swnm(open.reward + (open.listing_reward ?? 0)) })}</Body>
          </View>
          <Button kind="secondary" label={t("common.close")} onPress={() => setOpen(null)} testID="seal-close" />
        </Card>
      </Rise>
    );
  }
  return (
    <Rise>
      <H1 scene="seal" lead={t("mobile.seals.intro")}>{t("mobile.seals.title")}</H1>
      {parts}
      {error ? <Alert>{error}</Alert> : null}
      {blocks === null && !error ? <Body muted>{t("common.loading")}…</Body> : null}
      {blocks && blocks.length === 0 ? <Body muted>{t("mobile.seals.empty")}</Body> : null}
      {blocks && blocks.length > 0 ? <Body muted>{t("mobile.seals.count", { count: blocks.length })}</Body> : null}
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 12 }}>
        {(blocks ?? []).map((b) => (
          <Pressable
            key={b.height}
            onPress={() => setOpen(b)}
            accessibilityRole="button"
            style={({ pressed }) => ({ width: "47%", maxWidth: 220, alignItems: "center", gap: 4, paddingVertical: 8, opacity: pressed ? 0.7 : 1 })}
            testID={`seal-${b.height}`}
          >
            <SealImage b={b} size={136} />
            <Text style={{ color: palette.text, fontFamily: DISPLAY, fontWeight: "500", fontSize: 20, letterSpacing: -0.4 }}>{b.height.toLocaleString("en-US")}</Text>
            <Text style={{ color: palette["text-secondary"], fontSize: 13 }}>{utc(b.timestamp).slice(0, 10)}</Text>
          </Pressable>
        ))}
      </View>
    </Rise>
  );
}
