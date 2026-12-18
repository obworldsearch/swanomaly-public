// State of a copy-to-clipboard control: idle, copied, failed. Pure, so it is unit-tested; the hook
// that drives it is in `useCopy.ts`.

export type CopyState = "idle" | "copied" | "failed";
export type CopyEvent = "success" | "error" | "reset";

/** How long the confirmation stays visible. */
export const COPY_RESET_MS = 1800;

export function copyReducer(state: CopyState, event: CopyEvent): CopyState {
  if (event === "success") return "copied";
  if (event === "error") return "failed";
  return state === "idle" ? state : "idle";
}

/** Text for the live region that tells a screen-reader user what happened; empty when idle. */
export function copyMessage(state: CopyState, subject: string = "Value"): string {
  if (state === "copied") return `${subject} copied to clipboard`;
  if (state === "failed") return `Could not copy the ${subject.toLowerCase()}. Select it and copy it manually`;
  return "";
}

export interface ClipboardLike {
  writeText(text: string): Promise<void>;
}

/** Writes to the clipboard; never throws. Without a clipboard (insecure page, old browser) it fails. */
export async function copyText(text: string, clipboard?: ClipboardLike | null): Promise<"copied" | "failed"> {
  if (!clipboard) return "failed";
  try {
    await clipboard.writeText(text);
    return "copied";
  } catch {
    return "failed";
  }
}
