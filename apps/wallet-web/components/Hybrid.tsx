"use client";
// The one plain sentence about the hybrid address: what it is and what it costs. The size and the fee come from the
// wallet's fee rule (`paymentCost`), so the figure follows the node's rule instead of being typed here.
import { swnm } from "@swanomaly/ui";
import { Icon } from "@swanomaly/ui/components";
import { hybridExplanation, paymentCost } from "@swanomaly/wallet";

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
