// Small helpers shared by the components.

/** Joins class names, skipping anything falsy. */
export function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

/** Gallery and visual tests can freeze an interaction state (the real :hover, :active and
 * :focus-visible rules apply to the same selectors). */
export type ForcedState = "hover" | "active" | "focus";
