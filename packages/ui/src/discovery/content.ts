// What a visitor reads about discoveries, in one place so the explorer and the website cannot drift apart or contradict ADR 0100.
//
// The wording rules, kept here because every sentence below follows them:
//  - a model score and a candidate are never called a discovery;
//  - a claim names the model, never the world ("in the table's model");
//  - no figure that is not read from the chain or from the founder's signed file, and no date;
//  - the pipeline is a STANDARD a finding has to meet, not a report that anything runs.
import type { IconName } from "../components/icons.tsx";

export type CriterionKey = "plausible" | "novel" | "reproduced" | "expert";

export interface Criterion {
  key: CriterionKey;
  letter: "a" | "b" | "c" | "d";
  name: string;
  /** One plain sentence. */
  plain: string;
  /** What must exist before the criterion counts. */
  needs: readonly string[];
  /** What it never means. */
  never: string;
  icon: IconName;
}

/** The four criteria of ADR 0100, in its order. */
export const CRITERIA: readonly Criterion[] = [
  {
    key: "plausible",
    letter: "a",
    name: "Physically plausible",
    plain: "The outcome is possible inside the table's own validated model, and the model has been checked against real measurements.",
    needs: [
      "A signed table document whose known cases pass.",
      "A real-data check that has run and passed. A table without one can only ever produce candidates.",
      "A rarity the table can rank, not sitting on a cap, inside the model's stated limits.",
    ],
    never: "It does not say the event happens in the real world. It says the model allows it, and that the model passed its own real-data check.",
    icon: "check-circle",
  },
  {
    key: "novel",
    letter: "b",
    name: "Not found in what we can check",
    plain: "A written search of the catalogues, datasets and publications that could already hold it came back empty.",
    needs: [
      "A search record: every source searched, with its version or DOI, its licence, the query run and the result.",
      "No source holds a prior record of the outcome.",
    ],
    never: "The claim is \u201cnot found in the listed sources\u201d. It is never \u201cunknown to science\u201d.",
    icon: "search",
  },
  {
    key: "reproduced",
    letter: "c",
    name: "Reproduced independently",
    plain: "A second implementation, written separately from the reference simulator, reaches the same kind of event.",
    needs: [
      "Bit-exact regeneration of the outcome from its public record.",
      "A second implementation that shares no stepping code with the reference, with a finer time step where the model has one.",
      "The robustness check passed on the outcome.",
    ],
    never: "Running the same code again proves nothing new. Independence is the whole point of this proof.",
    icon: "refresh",
  },
  {
    key: "expert",
    letter: "d",
    name: "Confirmed by an expert",
    plain: "A named person who knows the field, from outside the project, has said in writing that the finding holds.",
    needs: [
      "A named person with stated competence in the table's field, outside the project, contacted by the founder under a written agreement.",
      "A dated written statement, kept, with its SHA-256 fingerprint on record.",
    ],
    never: "Neither the founder, nor the team, nor any model counts as the expert.",
    icon: "eye",
  },
] as const;

export const SIGNATURE_STEP = {
  name: "The founder's signature",
  plain: "Only when the four records exist, the founder confirms with two of his keys. The signatures cover the evidence itself, so changing one character afterwards breaks them.",
  needs: [
    "All four evidence records, complete.",
    "Two distinct founder keys.",
  ],
  never: "Nothing else confirms a discovery: not the protocol, not a miner, not a model, not a score.",
} as const;

export interface Rung {
  key: "score" | "candidate" | "discovery";
  name: string;
  tagline: string;
  body: string;
  never: string;
  /** Where a visitor meets it. */
  where: string;
}

/** Three different things that must never be called by each other's name. */
export const RUNGS: readonly Rung[] = [
  {
    key: "score",
    name: "A model score",
    tagline: "A measurement of a small AI model",
    body: "Every 720 blocks, each table's model is scored on simulation runs it never trained on, against a constant baseline guess. The score says how much the model learned. It changes nothing that is accepted or paid.",
    never: "It says nothing about the world and is never a discovery.",
    where: "Shown as a measurement, per table, on the AI page of the explorer.",
  },
  {
    key: "candidate",
    name: "A candidate",
    tagline: "A rare outcome someone proposes to study",
    body: "A rare simulated outcome, or a pattern among winners. Rarity is cheap: miners make millions of attempts, so extremes always turn up by chance. Anything short of the four proofs stays a candidate, however rare it is.",
    never: "It is never announced, and never called a discovery.",
    where: "Not listed. Only a count appears, when the founder chooses to publish counts.",
  },
  {
    key: "discovery",
    name: "A discovery",
    tagline: "Four proofs and the founder's signature",
    body: "A rare outcome that meets all four criteria, with the four evidence records on file, confirmed by the founder with two of his keys. It is stated about the table's model, in the words the evidence supports.",
    never: "It is not a forecast of real events, and it is not a promise of anything.",
    where: "Listed in the ledger on this page, with its records and its signature check.",
  },
] as const;

export interface Stage {
  key: string;
  name: string;
  /** What a claim has to survive here. */
  ask: string;
  /** What decides it. */
  how: string;
  icon: IconName;
  /** A short margin note: which proof the stage feeds. */
  tag?: string;
}

/** The path a claim must travel, from a winning block to a confirmed finding. A standard, not a status report. */
export const STAGES: readonly Stage[] = [
  {
    key: "intake",
    name: "Intake",
    ask: "Can anyone see exactly what happened?",
    how: "A winning attempt is public and replayable: anyone can regenerate it bit for bit from the block. A finding that cannot be regenerated stops here.",
    icon: "inbox",
  },
  {
    key: "triage",
    name: "Triage",
    ask: "Is it worth the cost of a proper look?",
    how: "Rank by how rare it is, how far it sits from everything already catalogued, how cheap it is to reproduce, and whether the table has real data to test against. Most candidates stop here, which is the point of the cheap check.",
    icon: "filter",
  },
  {
    key: "measure",
    name: "Measure",
    ask: "How likely is the event, once the selection is removed?",
    how: "Estimate its probability with an estimator that does not care which attempts won, with an interval, and compare it with a null baseline. Winners are the most extreme runs, so counting winners proves nothing.",
    icon: "activity",
  },
  {
    key: "hypothesis",
    name: "Hypothesis",
    ask: "What exactly is claimed, and how will it be tested?",
    how: "State the claim and the test in writing before looking at held-back data. Every try is counted, failed ones included, and the pass line is corrected for how many were made.",
    icon: "help",
  },
  {
    key: "real",
    name: "Real-data test",
    ask: "Does it hold on measurements the selection never saw?",
    how: "Run the written test on real data kept out of every fit. It passes or fails on a line drawn beforehand. This is the evidence behind the first proof.",
    icon: "search",
    tag: "Feeds proof a",
  },
  {
    key: "rerun",
    name: "Re-run and report",
    ask: "Does an independent implementation see the same thing?",
    how: "A second implementation that shares no stepping code reproduces the event. A written report states the evidence, the limits and what was not checked. This is the evidence behind the third proof.",
    icon: "refresh",
    tag: "Feeds proof c",
  },
  {
    key: "confirm",
    name: "Founder's confirmation",
    ask: "Do all four proofs exist, and does the founder sign?",
    how: "The search record (proof b) and the outside expert's statement (proof d) join the other two. Only then can the founder confirm, with two keys. An empty end of the path is a normal result.",
    icon: "shield-check",
    tag: "Proofs b and d, then the signature",
  },
] as const;

export const BIAS = {
  title: "Mining proposes. It never proves.",
  lead: "Miners keep the winners, and the winners are the most extreme runs. Something that looks common among winners may only look common because winners were picked. Try it: every dot below comes from the same random source, so nothing here is special.",
  controlLabel: "Keep only the most extreme",
  rerollLabel: "Draw again",
  everyone: "Average of everyone",
  winners: "Average of the winners",
  toy: "A toy example drawn in your browser from random numbers. It uses no data from the network.",
  fixTitle: "What fixes it",
  fix: [
    "Measure with an estimator that ignores who won, and state its interval.",
    "Count every try, so luck cannot hide in the ones that were not reported.",
    "Test on real data the selection never touched, with the line drawn beforehand.",
  ],
} as const;

/** What this page does not do, said plainly. */
export const NEVER = [
  "It does not announce anything by itself: a finding appears here only after the founder signs it.",
  "It does not list candidates, scores or patterns. Those are not discoveries.",
  "It does not forecast real events, and it makes no promise about whether anything will ever be listed.",
  "Neither the protocol nor any miner can confirm, announce or claim a discovery.",
] as const;

/** The caveat the confirmation rule itself carries (ADR 0100). */
export const CAVEAT =
  "The signatures prove which exact text the founder approved. The records are checked for completeness and consistency, not for truth: read them as a reviewer would.";
