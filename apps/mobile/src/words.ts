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

/** Under the device lock switch. Android stores a phrase behind a lock only with a fingerprint or a strong face unlock. */
export function deviceLockHelp(canLock: boolean, on: boolean): string {
  if (!canLock) return "This phone has no fingerprint or strong face unlock set up, so the wallet opens without asking. Set one up in the phone's settings, then turn the lock on in Settings.";
  return on ? "Opening the wallet and sending a payment ask for your fingerprint or face." : "The wallet opens without asking. Payments still ask you to confirm.";
}

/** A payment the phone did not confirm: nothing was signed, and the person is told why nothing happened. */
export const NOT_CONFIRMED = "Nothing was sent: the phone did not confirm it was you. Sending needs a screen lock (PIN, pattern or fingerprint) on this phone.";

/** Shown when the phrase cannot be read after the lock was asked. */
export const UNLOCK_FAILED = "The phone did not confirm it was you. Try again. If you changed your fingerprints since the wallet was saved, the phone has erased the key: use another wallet and restore with your recovery phrase.";

