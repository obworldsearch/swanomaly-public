"use client";
// The hybrid address: the one plain sentence about what it is and what it costs, and the page that explains the wallet's two
// accounts. The sizes and the fees come from the wallet's fee rule (`paymentCost`), so the figures follow the node's rule
// instead of being typed here.
import { swnm } from "@swanomaly/ui";
import { Badge, Button, Icon } from "@swanomaly/ui/components";
import { CHAIN_ID, hybridExplanation, kilobytes, paymentCost } from "@swanomaly/wallet";

import { useActive } from "../lib/active.tsx";
import { useChain } from "../lib/chain.tsx";
import { addressPrefix } from "../lib/network.ts";
import { hrefOf } from "../lib/route.ts";
import { AddressBlock, Card, CopyButton, Emblem, KIND_ICON, PageTitle } from "./bits.tsx";
import type { Session } from "./Wallet.tsx";

export function HybridSentence({ chainId, boxed = false }: { chainId: number; boxed?: boolean }) {
  const cost = paymentCost("hybrid", chainId);
  const text = hybridExplanation(cost, swnm(cost.fee));
  if (!boxed)
    return (
      <p className="w-muted w-hybrid" data-testid="hybrid-sentence">
        {text}
      </p>
    );
  return (
    <div className="w-note">
      <Icon name="shield-check" size={20} />
      <p className="w-muted" data-testid="hybrid-sentence">
        {text}
      </p>
    </div>
  );
}

/** One phrase, two accounts: what each is for, what each costs, and what to do with funds on the older one. */
export function HybridPage({ session }: { session: Session }) {
  const chain = useChain();
  const { set } = useActive();
  const chainId = CHAIN_ID[session.network];
  const hybrid = paymentCost("hybrid", chainId);
  const classical = paymentCost("ed25519", chainId);
  const old = chain.classical && (chain.classical.balance > 0 || chain.classical.nonce > 0);
  return (
    <>
      <PageTitle lead="One recovery phrase gives your wallet two accounts. Use the hybrid one: it is the primary address, and it is protected by two keys.">Your two addresses</PageTitle>

      <Card className="w-hybrid-hero" lift>
        <Emblem size={200} />
        <div className="w-hybrid-hero__text">
          <h2 className="w-card__title">Two keys must agree</h2>
          <p className="w-muted">
            Your hybrid address is bound to an Ed25519 key and a quantum-resistant ML-DSA-65 key. A payment is valid only when both signatures check out, so breaking one key is not enough to take your funds.
          </p>
        </div>
      </Card>

      <div className="w-compare">
        <Card className="w-compare__col" tone="positive">
          <div className="w-compare__head">
            <Badge tone="success" icon={KIND_ICON.hybrid}>
              Hybrid · primary
            </Badge>
            <h2 className="w-card__title">The address to share</h2>
          </div>
          <AddressBlock address={session.accounts.hybrid.address} testId="hybrid-address-page" />
          <dl className="w-facts">
            <div className="w-fact">
              <dt>Starts with</dt>
              <dd>
                <code className="w-code-inline">{addressPrefix(session.network)}</code>
              </dd>
            </div>
            <div className="w-fact">
              <dt>Signed with</dt>
              <dd>Ed25519 and ML-DSA-65</dd>
            </div>
            <div className="w-fact">
              <dt>A payment weighs</dt>
              <dd>
                about {kilobytes(hybrid.bytes)}, fee about {swnm(hybrid.fee)}
              </dd>
            </div>
            <div className="w-fact">
              <dt>Quantum-resistant</dt>
              <dd>Yes, in the signature</dd>
            </div>
          </dl>
          <div className="w-actions">
            <CopyButton text={session.accounts.hybrid.address} label="Copy the hybrid address" />
            <Button
              variant="ghost"
              onClick={() => {
                set("hybrid");
                window.location.hash = hrefOf("receive");
              }}
            >
              Show its QR code
            </Button>
          </div>
        </Card>

        <Card className="w-compare__col">
          <div className="w-compare__head">
            <Badge tone="neutral" icon={KIND_ICON.classical}>
              Classical · advanced
            </Badge>
            <h2 className="w-card__title">Kept so nothing is hidden</h2>
          </div>
          <AddressBlock address={session.accounts.classical.address} testId="classical-address" />
          <dl className="w-facts">
            <div className="w-fact">
              <dt>Starts with</dt>
              <dd>
                <code className="w-code-inline">{addressPrefix(session.network)}</code>
              </dd>
            </div>
            <div className="w-fact">
              <dt>Signed with</dt>
              <dd>Ed25519 only</dd>
            </div>
            <div className="w-fact">
              <dt>A payment weighs</dt>
              <dd>
                about {kilobytes(classical.bytes)}, fee about {swnm(classical.fee)}
              </dd>
            </div>
            <div className="w-fact">
              <dt>Quantum-resistant</dt>
              <dd>No</dd>
            </div>
          </dl>
          <div className="w-actions">
            <CopyButton text={session.accounts.classical.address} label="Copy the classical address" />
          </div>
        </Card>
      </div>

      <Card title="What to do">
        <ol className="w-howto">
          <li>
            <strong>Give out the hybrid address.</strong> It is the primary address of your wallet, and the one shown first everywhere.
          </li>
          <li>
            <strong>{old ? "You have activity on the classical address." : "Nothing is needed on the classical address."}</strong>{" "}
            {old ? "Its funds are yours and stay visible on Home. You can move them to the hybrid address with one payment, or convert it in place, from Settings." : "If someone pays an older address of yours, the funds appear on Home and you can move them from Settings."}
          </li>
          <li>
            <strong>Both come from the same 24 words.</strong> There is nothing extra to back up.
          </li>
        </ol>
        <div className="w-actions">
          <a className="swn-btn" data-variant="secondary" data-size="md" href={hrefOf("settings")}>
            <span className="swn-btn__label">Open Settings</span>
          </a>
        </div>
      </Card>
    </>
  );
}
