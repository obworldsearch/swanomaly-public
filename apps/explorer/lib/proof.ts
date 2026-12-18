// The proof panel's steps: what `verifyBlock` found, told in the order a reader follows a block (attempt, link,
// work, replay, shares, rewards). Pure, so the panel only renders it and the tests can pin it down.
import type { Check, Verdict } from "./verify.ts";

/** `skipped` is not a proof state: the step did not apply or did not run. */
export type StepState = "verified" | "replayed" | "pending" | "rejected" | "skipped";

export interface ProofStep {
  id: "header" | "parent" | "work" | "replay" | "shares" | "rewards";
  title: string;
  /** What the step checks, in one sentence that does not depend on the result. */
  question: string;
  /** What was found. Empty while pending. */
  detail: string;
  state: StepState;
}

const QUESTION: Record<ProofStep["id"], { title: string; question: string }> = {
  header: { title: "Header", question: "Do the header bytes give this block's hash, nonce and trace digest?" },
  parent: { title: "Link to the parent", question: "Does the header point at the block below, as recomputed here?" },
  work: { title: "Proof of work", question: "Is the ticket of the winning attempt under the target for this rarity?" },
  replay: { title: "Replay of the attempt", question: "Does running the table's reference simulator on the template and nonce give the trace digest?" },
  shares: { title: "Paid shares", question: "Do the paid shares give the header's root, each with its own ticket under the share target?" },
  rewards: { title: "Reward split", question: "Do the amounts follow the fixed split of the subsidy and the fees?" },
};

const find = (checks: readonly Check[], name: Check["name"]) => checks.find((c) => c.name === name);

function fromChecks(checks: readonly (Check | undefined)[]): { state: StepState; detail: string } {
  const present = checks.filter((c): c is Check => Boolean(c));
  if (present.length === 0) return { state: "pending", detail: "" };
  const failed = present.find((c) => c.status === "fail");
  if (failed) return { state: "rejected", detail: failed.detail };
  const ran = present.filter((c) => c.status === "ok");
  if (ran.length === 0) return { state: "skipped", detail: present[0]!.detail };
  return { state: "verified", detail: ran.map((c) => c.detail).join("; ") };
}

/**
 * The six steps. `verdict` is null until the browser has fetched the bytes and checked them: every step the browser
 * checks is then pending. The replay step is never run here: the simulator belongs to the nodes, and a block in the
 * chain was replayed by every node that accepted it.
 */
export function proofSteps(verdict: Verdict | null, opts: { genesis: boolean }): ProofStep[] {
  const checks = verdict?.checks ?? [];
  const mk = (id: ProofStep["id"], r: { state: StepState; detail: string }): ProofStep => ({ id, ...QUESTION[id], ...r });
  return [
    mk("header", fromChecks([find(checks, "header")])),
    mk("parent", fromChecks([find(checks, "parent")])),
    mk("work", fromChecks([find(checks, "proof of work")])),
    mk(
      "replay",
      opts.genesis
        ? { state: "skipped", detail: "The genesis block is not mined." }
        : { state: "replayed", detail: "Every node replays the winning attempt before it accepts a block. This page cannot run the simulator: replay it yourself with the template and the nonce." },
    ),
    mk("shares", fromChecks([find(checks, "share root"), find(checks, "paid shares"), find(checks, "share target")])),
    mk("rewards", fromChecks([find(checks, "reward split")])),
  ];
}

export type Overall = "verified" | "rejected" | "pending";

/** The headline: rejected when any step failed, verified when every step this browser runs passed, else pending. */
export function overall(steps: readonly ProofStep[]): Overall {
  if (steps.some((s) => s.state === "rejected")) return "rejected";
  const browser = steps.filter((s) => s.id !== "replay" && s.state !== "skipped");
  if (browser.length > 0 && browser.every((s) => s.state === "verified")) return "verified";
  return "pending";
}

/** When each of `count` steps appears and when it settles, in ms from the start of the assembly. */
export function assemblySchedule(count: number, stagger = 240, settle = 420): { appear: number; settled: number }[] {
  return Array.from({ length: count }, (_, i) => ({ appear: i * stagger, settled: i * stagger + settle }));
}
