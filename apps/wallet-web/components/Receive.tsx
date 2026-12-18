"use client";
// Receive: the QR code and the hybrid address, one tap to copy with a clear confirmation; the classical address is collapsed.
import { CHAIN_ID } from "@swanomaly/wallet";
import { Badge } from "@swanomaly/ui/components";

import { AddressBlock, Card, CopyButton, KIND_ICON, PageTitle, Qr } from "./bits.tsx";
import { HybridSentence } from "./Hybrid.tsx";
import type { Session } from "./Wallet.tsx";

export function Receive({ session }: { session: Session }) {
  return (
    <>
      <PageTitle lead="Share this address to get paid. It is safe to share: it only lets people send to you.">Receive</PageTitle>
      <Card className="w-receive">
        <div className="w-receive__qr">
          <Qr text={session.address} />
        </div>
        <div className="w-receive__body">
          <Badge tone="success" icon={KIND_ICON.hybrid}>
            Hybrid address
          </Badge>
          <AddressBlock address={session.address} testId="address" />
          <CopyButton text={session.address} label="Copy address" variant="primary" size="lg" fullWidth />
          <p className="w-muted">Only send {session.network} SWNM to this address.</p>
          <HybridSentence chainId={CHAIN_ID[session.network]} />
        </div>
      </Card>
      <details className="w-details w-details--card">
        <summary>Advanced: classical address</summary>
        <div className="w-details__body">
          <AddressBlock address={session.accounts.classical.address} testId="classical-address" />
          <CopyButton text={session.accounts.classical.address} label="Copy classical address" done="Copied" />
          <p className="w-muted">
            The address of wallets made before the hybrid default, from the same recovery phrase. It is not quantum-resistant. Funds sent to it are yours and stay visible on Home; use Settings, under Advanced, to move them to your hybrid address.
          </p>
        </div>
      </details>
    </>
  );
}
