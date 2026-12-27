// What the wallet says about the network it is on. Pure, so the words are tested: the mainnet speaks of its seven launch
// tables, the testnet says it is the testnet (and keeps its twelve tables), a development network says so.
import { HRP, type Network } from "@swanomaly/wallet";

export const networkLabel = (n: Network): string => ({ mainnet: "Mainnet", testnet: "Testnet", devnet: "Devnet" })[n];

/** The start of every address on a network, with its separator: `swnm1`, `tswnm1`, `dswnm1`. */
export const addressPrefix = (n: Network): string => `${HRP[n]}1`;

/** One plain paragraph about the chain, for the Home screen. No date, no price, no promise. */
export function networkNote(n: Network): { title: string; body: string } {
  if (n === "mainnet")
    return {
      title: "Proof of work made of simulations",
      body: "Every block is mined by running a scientific simulation, and every block also advances a small AI model that every full node computes, and one more that belongs to no mined table: eight training tasks in all. Seven launch tables share the mining equally, and the supply is capped at 20,000,000 SWNM.",
    };
  if (n === "testnet")
    return {
      title: "You are on the testnet",
      body: "The testnet keeps its own twelve tables and its own coins, to try the network. Testnet coins are not mainnet SWNM: never send one to a mainnet address.",
    };
  return { title: "You are on a development network", body: "This network is for building and testing the wallet. Its coins are not mainnet SWNM." };
}

/** How strong a password is for the vault, by length only: the vault is slow to attack, but a short password is still weak. */
export type Strength = { level: "empty" | "short" | "good" | "strong"; label: string; filled: 0 | 1 | 2 | 3 };

export function passwordStrength(password: string): Strength {
  const n = [...password].length;
  if (n === 0) return { level: "empty", label: "", filled: 0 };
  if (n < 12) return { level: "short", label: `${12 - n} more character${12 - n === 1 ? "" : "s"} to go`, filled: 1 };
  if (n < 16) return { level: "good", label: "Good. A few more characters make it stronger.", filled: 2 };
  return { level: "strong", label: "Strong", filled: 3 };
}
