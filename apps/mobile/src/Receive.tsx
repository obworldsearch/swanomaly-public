// Receive: the QR code of the hybrid address, the address in groups, a copy button that confirms, the classical address folded away.
import { useMemo } from "react";
import { Share, View } from "react-native";
import { Path, Svg } from "react-native-svg";
import { encode as qrEncode } from "uqr";

import { CHAIN_ID } from "@swanomaly/wallet";

import { CopyButton, HybridNote } from "./bits.tsx";
import { useChain } from "./chain.tsx";
import type { Ctx } from "./ctx.ts";
import { Rise } from "./motion.tsx";
import { isWeb } from "./platform.ts";
import { usePalette } from "./theme.ts";
import { AddressChunks, Badge, Banner, Button, H1 } from "./ui.tsx";
import { receiveLead } from "./words.ts";
import { AccountSwitcher, Hero } from "./wow.tsx";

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
  const p = usePalette();
  const { accounts, network, account, setAccount } = ctx;
  const chain = useChain();
  const current = accounts[account];
  const hybrid = account === "hybrid";
  const share = async () => {
    try {
      await Share.share({ message: current.address });
    } catch {
      // The person closed the sheet: nothing to do.
    }
  };
  return (
    <Rise>
      <Button kind="ghost" icon="left" label="Home" onPress={onBack} />
      <H1 lead={receiveLead(network)}>Receive</H1>
      <AccountSwitcher value={account} onChange={setAccount} addresses={{ hybrid: accounts.hybrid.address, classical: accounts.classical.address }} balances={{ hybrid: chain.hybrid ? chain.hybrid.balance : null, classical: chain.classical ? chain.classical.balance : null }} />
      <Hero live={hybrid}>
        <View style={{ alignItems: "center", gap: 14 }}>
          <View style={{ padding: 12, backgroundColor: "#F6F5F1", borderRadius: 8, borderWidth: 1, borderColor: p.hairline }}>
            <Qr text={current.address} />
          </View>
          {hybrid ? <Badge tone="success" icon="shield">Hybrid address · primary</Badge> : <Badge icon="lock">Classical address · advanced</Badge>}
        </View>
        <AddressChunks address={current.address} testID={hybrid ? "address" : "classical-address"} />
        <View style={{ flexDirection: "row", gap: 12 }}>
          <View style={{ flex: 1 }}>
            <CopyButton text={current.address} label={hybrid ? "Copy address" : "Copy classical address"} />
          </View>
          {isWeb ? null : <Button grow kind="secondary" icon="external" label="Share" onPress={() => void share()} testID="share-address" />}
        </View>
        {hybrid ? (
          <HybridNote chainId={CHAIN_ID[network]} />
        ) : (
          <Banner tone="warning" title="Prefer the hybrid address for new payments">
            Your recovery phrase also gives this classical address, the kind wallets used before the hybrid default. Funds sent to it are yours, but its Ed25519 key is not quantum-resistant. Move them in Settings, under Advanced.
          </Banner>
        )}
      </Hero>
    </Rise>
  );
}
