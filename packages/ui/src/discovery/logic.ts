// The pure parts of the interactive illustrations (no React, no DOM), so they can be tested on their own.

/** The sentence under the four proofs: what the visitor has built so far. */
export function verdict(met: readonly boolean[], signed: boolean): { tone: "candidate" | "ready" | "confirmed"; title: string; note: string } {
  const n = met.filter(Boolean).length;
  if (n === 4 && signed) return { tone: "confirmed", title: "Confirmed discovery", note: "All four proofs on record, and two founder keys signed. In this illustration only." };
  if (n === 4) return { tone: "ready", title: "Still a candidate", note: "All four proofs are on record. Only the founder's signature makes it a discovery." };
  return { tone: "candidate", title: "A candidate", note: `${n} of 4 proofs on record. However rare the outcome, it stays a candidate until all four exist.` };
}

export const BIAS_N = 140;
export const BIAS_LO = -3.4;
export const BIAS_HI = 3.4;

/** A small seeded generator (the same numbers on the server and in the browser). */
export function rng(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** The draw for one seed: values from one normal source, and a lane for each so dots do not hide each other. */
export function draw(seed: number, n = BIAS_N): Array<{ v: number; lane: number }> {
  const r = rng(seed);
  return Array.from({ length: n }, () => {
    const u = Math.max(r(), 1e-12);
    const v = Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * r());
    return { v: Math.max(BIAS_LO + 0.1, Math.min(BIAS_HI - 0.1, v)), lane: r() };
  });
}

/** Averages of everyone and of the `keep` most extreme (a share between 0 and 1), and the value where the winners start. */
export function averages(values: readonly number[], keep: number): { all: number; winners: number; cut: number } {
  const sorted = [...values].sort((a, b) => b - a);
  const k = Math.max(1, Math.round(sorted.length * keep));
  const top = sorted.slice(0, k);
  const mean = (xs: readonly number[]) => xs.reduce((s, x) => s + x, 0) / xs.length;
  return { all: mean(values), winners: mean(top), cut: top[top.length - 1]! };
}
