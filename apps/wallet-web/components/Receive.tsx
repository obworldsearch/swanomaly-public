"use client";
// Receive: a QR code and the address, one tap to copy with a clear confirmation. The hybrid address is the one to share; the
// classical address is one tap away, labelled for what it is.
import { useMemo, useState } from "react";
import { encode as qrEncode } from "uqr";

import { Badge, Banner, Button, Segmented } from "@swanomaly/ui/components";
import { QrPlate, qrGeometry } from "@swanomaly/ui/wallet";
import { CHAIN_ID } from "@swanomaly/wallet";

import { useActive } from "../lib/active.tsx";
import { addressPrefix, networkLabel } from "../lib/network.ts";
import { hrefOf } from "../lib/route.ts";
import { AddressBlock, Card, CopyButton, KIND_ICON, KIND_LABEL, PageTitle } from "./bits.tsx";
import { HybridSentence } from "./Hybrid.tsx";
import type { Session } from "./Wallet.tsx";

export function Receive({ session }: { session: Session }) {
  const { kind, set } = useActive();
  const address = session.accounts[kind].address;
  const [flash, setFlash] = useState(0);
  const geometry = useMemo(() => qrGeometry(qrEncode(address, { ecc: "Q", border: 0 }).data), [address]);
  const canShare = typeof navigator !== "undefined" && typeof navigator.share === "function";
  return (
    <>
      <PageTitle lead="Share this address to get paid. It is safe to share: it only lets people send to you.">Receive</PageTitle>
      <Segmented
        label="Address to receive on"
        value={kind}
        onChange={(v) => set(v === "classical" ? "classical" : "hybrid")}
        options={[
          { value: "hybrid", label: "Hybrid", icon: KIND_ICON.hybrid },
          { value: "classical", label: "Classical", icon: KIND_ICON.classical },
        ]}
      />
      <Card className="w-receive" lift>
        <div className="w-receive__qr">
          <QrPlate geometry={geometry} label={`QR code of ${address}`}>
            Scan with a {networkLabel(session.network).toLowerCase()} wallet
          </QrPlate>
        </div>
        <div className="w-receive__body">
          <Badge tone={kind === "hybrid" ? "success" : "neutral"} icon={KIND_ICON[kind]}>
            {KIND_LABEL[kind]}
          </Badge>
          <AddressBlock address={address} testId="address" flash={flash > 0} key={`${address}-${flash}`} />
          <div className="w-actions">
            <CopyButton text={address} label="Copy address" variant="primary" size="lg" onCopied={() => setFlash((n) => n + 1)} />
            {canShare ? (
              <Button variant="secondary" size="lg" iconStart="upload" onClick={() => void navigator.share({ text: address }).catch(() => {})}>
                Share
              </Button>
            ) : null}
          </div>
          <p className="w-muted">
            Only send {networkLabel(session.network).toLowerCase()} SWNM to this address. It starts with <code className="w-code-inline">{addressPrefix(session.network)}</code>.
          </p>
          {kind === "hybrid" ? (
            <HybridSentence chainId={CHAIN_ID[session.network]} />
          ) : (
            <Banner tone="info" title="This is your classical address">
              It is the address of wallets made before the hybrid default, from the same recovery phrase. Funds sent here are yours and stay visible on Home, but it is not quantum-resistant.{" "}
              <a className="w-link" href={hrefOf("settings")}>
                Move them to your hybrid address
              </a>
              .
            </Banner>
          )}
        </div>
      </Card>
    </>
  );
}
