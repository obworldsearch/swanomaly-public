// Errors for people: what happened and what to do, in plain English (premium direction, section 6). The core's own text is
// kept apart as technical detail, one click away; it is never the headline. Pure and unit-tested.

export interface Advice {
  /** What happened. */
  title: string;
  /** What to do next, one sentence. */
  todo: string;
  /** The core's own message, for the technical-detail disclosure and the diagnostics. */
  detail: string;
}

const RULES: Array<[RegExp, string, string]> = [
  [/lost contact with its mining core|failed to fetch|bridge answered/i, "The app lost contact with its mining core", "Close the app and open it again. If this keeps happening, copy the report from the Diagnostics screen and send it to support."],
  [/refusing the template|not the pool address|pays .* not your payout/i, "The node offered work for another address", "Check the pool address and the payout address in Network settings, then start mining again."],
  [/wrong password|bad password|decrypt|authentication failed|aead/i, "That password did not match", "Type it again, mind the capitals. If you forgot it, restore the wallet from your 24-word recovery phrase."],
  [/locked|unlock/i, "The wallet is locked", "Unlock it with your password, then try again."],
  [/recovery phrase|mnemonic|bad phrase|not a phrase|24 words/i, "The recovery phrase is not valid", "Check every word and their order. A recovery phrase has exactly 24 words."],
  [/memo/i, "The memo is too long", "Shorten it to 128 bytes, or leave it empty."],
  [/not enough|insufficient|spendable|exceeds? the balance/i, "There is not enough spendable balance", "Lower the amount, or wait for the pending payments and the network fee to be covered."],
  [/positive|amount|whole number of cygnets/i, "The amount is not valid", "Enter a positive amount with at most 8 decimals."],
  [/set up a wallet|wallet or a payout address|no wallet or payout/i, "There is nowhere to send rewards yet", "Create a wallet, or add a payout address, then try again."],
  [/is not a (mainnet|testnet|devnet) address/i, "This address is for another network", "The node is on a different network than the app is set to. Install the latest version of the app, or choose the right network in Network settings."],
  [/checksum|bech32|address|hrp|wrong network/i, "That address does not look right for this network", "Copy it again from its owner and check that it starts with the prefix of this network."],
  [/package|signature|release key|engine|no engine/i, "The mining engine could not be loaded", "Check your internet connection and start mining again. If it keeps failing, copy the diagnostics and send them to support."],
  [/unreachable|refused|timed out|timeout|connect|dns|resolve|transport|broken pipe|unavailable|error sending request|network is down|offline/i, "Could not reach the network", "Check your internet connection and the node address in Network settings, then try again."],
  [/nonce|already known|replace|mempool/i, "The network did not accept the payment yet", "Wait a minute for the last payment to be included in a block, then try again."],
];

/** Plain-language title and next step for a message from the core or the network. Never throws. */
export function explainError(raw: unknown): Advice {
  const detail = (typeof raw === "string" ? raw : raw instanceof Error ? raw.message : String(raw ?? "")).trim();
  for (const [pattern, title, todo] of RULES) if (pattern.test(detail)) return { title, todo, detail };
  return {
    title: "Something went wrong",
    todo: "Try again. If it keeps happening, copy the diagnostics from the Diagnostics screen and send them to support.",
    detail,
  };
}
