// Receive: the QR code of the hybrid address, the address in groups, a copy button that confirms, the classical address folded away.
import { useMemo } from "react";
import { View } from "react-native";
import { Path, Svg } from "react-native-svg";
import { encode as qrEncode } from "uqr";

import { CHAIN_ID } from "@swanomaly/wallet";

import { CopyButton, HybridNote } from "./bits.tsx";
import type { Ctx } from "./ctx.ts";
import { Rise } from "./motion.tsx";
import { AddressChunks, Badge, Banner, Body, Button, Card, Details, H1 } from "./ui.tsx";

export function Qr({ text, size = 220 }: { text: string; size?: number }) {
  const { data, size: n } = useMemo(() => qrEncode(text, { ecc: "M", border: 2 }), [text]);
  const d = useMemo(() => {
    const cells: string[] = [];
    data.forEach((row, y) => row.forEach((on, x) => on && cells.push(`M${x} ${y}h1v1h-1z`)));
    return cells.join("");
  }, [data]);
  return (
    <Svg width={size} height={size} viewBox={`0 0 ${n} ${n}`} accessibilityLabel={`QR code of ${text}`}>
      <Path d={`M0 0h${n}v${n}h-${n}z`} fill="#F6F5F1" />
      <Path d={d} fill="#0B0B0F" />
    </Svg>
  );
}

export function Receive({ ctx, onBack }: { ctx: Ctx; onBack: () => void }) {
  const { accounts, network } = ctx;
  return (
    <Rise>
      <Button kind="ghost" icon="left" label="Home" onPress={onBack} />
      <H1 lead={`Share this address to get paid. Only send ${network} SWNM to it.`}>Receive</H1>
      <Card>
        <View style={{ alignItems: "center", gap: 12 }}>
          <View style={{ padding: 8, backgroundColor: "#F6F5F1", borderRadius: 8 }}>
            <Qr text={accounts.hybrid.address} />
          </View>
          <Badge tone="success" icon="shield">Hybrid address</Badge>
        </View>
        <AddressChunks address={accounts.hybrid.address} testID="address" />
        <CopyButton text={accounts.hybrid.address} label="Copy address" />
        <HybridNote chainId={CHAIN_ID[network]} />
      </Card>
      <Card>
        <Details title="Advanced: classical address" testID="classical-toggle">
          <Body muted>Your recovery phrase also gives a classical address, the kind wallets used before the hybrid default. It is not quantum-resistant. Funds sent to it are yours; move them in Settings, under Advanced.</Body>
          <AddressChunks address={accounts.classical.address} testID="classical-address" />
          <CopyButton text={accounts.classical.address} label="Copy classical address" />
          <Banner tone="info">Prefer the hybrid address above for new payments.</Banner>
        </Details>
      </Card>
    </Rise>
  );
}
