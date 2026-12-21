// Sentences that depend on the network, kept apart from the screens so that they are tested: the address prefix a person will
// see, and what the app says about the network it is on. The testnet and the devnet are never described as the mainnet.
import { HRP, type Network } from "@swanomaly/wallet";

/** The first group of an address of this network: "swnm1" on the mainnet, "tswnm1" on the testnet, "dswnm1" on a devnet. */
export const addressPrefix = (network: Network) => `${HRP[network]}1`;

/** The line under the welcome buttons. */
export function networkLine(network: Network): string {
  const prefix = addressPrefix(network);
  return network === "mainnet" ? `Network: mainnet. Addresses start with ${prefix}.` : `Network: ${network}. This is not the mainnet; addresses start with ${prefix}.`;
}

/** The hint under the recipient field of Send. */
export const recipientHint = (network: Network) => `A ${network} address, starting with ${addressPrefix(network)}. The checksum is checked as you type.`;

/** What Receive says about where to send funds. */
export const receiveLead = (network: Network) => `Share this address to get paid. Only send ${network} SWNM to it.`;
